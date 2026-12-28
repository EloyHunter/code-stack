use super::*;

// The map counts every run of a schedule but returns only the latest ones.
const LISTED_RUNS: usize = 100;

fn statuses(c: &Connection, scopes: &Scopes) -> DbResult<Vec<Status>> {
    PROVIDERS.iter().zip(scopes).map(|(&provider,scope)|{
        if let Some(id)=scope{
            let result=c.query_row("SELECT state,message,updated,projects,threads FROM sources WHERE provider=?1 AND scope=?2",
                params![provider,id],|r|Ok(Status{provider:provider.into(),state:r.get(0)?,message:r.get(1)?,updated:r.get(2)?,projects:r.get(3)?,threads:r.get(4)?})).optional()?;
            if let Some(s)=result{return Ok(s);}
        }
        let (state,message)=if scope.is_some(){("pending","Ready to index local metadata.")}else{("unavailable","A supported active local profile could not be verified.")};
        Ok(Status{provider:provider.into(),state:state.into(),message:message.into(),updated:0,projects:0,threads:0})
    }).collect()
}

// Ranges count local calendar days, unlike the rolling `days` filter.
pub(super) fn range_bounds(c: &Connection, range: &str, now: i64) -> DbResult<(String, String)> {
    let (first, last) = match range {
        "today" => (0, 0),
        "yesterday" => (1, 1),
        "3days" => (2, 0),
        "month" => (29, 0),
        _ => (6, 0),
    };
    c.query_row(
        "SELECT date(d,?2),date(d,?3) FROM (SELECT date(?1/1000,'unixepoch','localtime') d)",
        params![now, format!("-{first} days"), format!("-{last} days")],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
}

pub fn page(c: &Connection, scopes: &Scopes, q: &Query) -> DbResult<Page> {
    page_at(c, scopes, q, now())
}

pub(super) fn page_at(c: &Connection, scopes: &Scopes, q: &Query, now: i64) -> DbResult<Page> {
    let tx = c.unchecked_transaction()?;
    let page = query_in(&tx, scopes, q, now, false)?;
    tx.commit()?;
    Ok(page)
}

// The project preview uses the same filters and graph, without a display
// page, collapsed groups or a per-schedule list cap. Its caller owns the
// transaction so that the note, membership and matches share a snapshot.
pub(super) fn query_in(
    tx: &Connection,
    scopes: &Scopes,
    q: &Query,
    now: i64,
    complete: bool,
) -> DbResult<Page> {
    let items = inventory(tx, scopes)?;
    let group = grouping(&items, &q.org, q.by_app);
    let sources = statuses(tx, scopes)?;
    let by_key: HashMap<_, _> = items.iter().map(|p| (&p.k, p)).collect();
    let choices = items
        .iter()
        .map(|p| Choice {
            key: p.k.clone(),
            name: if p.path.is_empty() {
                format!("{} · {}", p.name, p.provider)
            } else {
                format!("{} · {} · {}", p.name, p.provider, p.path)
            },
        })
        .collect();
    let mut sections = BTreeSet::new();
    let mut groups = BTreeMap::<String, ProjectRow>::new();
    let mut empty_allowed = HashSet::new();
    let mut group_text: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut group_tags: HashMap<&str, HashSet<&str>> = HashMap::new();
    for p in &items {
        let g = group[&p.k].as_str();
        let text = group_text.entry(g).or_default();
        text.push(&p.name);
        text.push(&p.path);
        if let Some(alias) = q.org.aliases.get(&p.k) {
            text.push(alias);
        }
        if let Some(tags) = q.org.tags.get(&p.k) {
            group_tags
                .entry(g)
                .or_default()
                .extend(tags.iter().map(String::as_str));
            text.extend(tags.iter().map(String::as_str));
        }
    }
    tx.execute_batch("DROP TABLE IF EXISTS temp.visible; DROP TABLE IF EXISTS temp.personal;
        CREATE TEMP TABLE visible(p TEXT PRIMARY KEY,g TEXT NOT NULL,display TEXT NOT NULL,provider TEXT NOT NULL,pinned INTEGER NOT NULL,
           section TEXT NOT NULL,extra TEXT NOT NULL,hastag INTEGER NOT NULL);
        CREATE TEMP TABLE personal(k TEXT PRIMARY KEY,alias TEXT NOT NULL,extra TEXT NOT NULL,pin INTEGER NOT NULL,hastag INTEGER NOT NULL,recent INTEGER);")?;
    {
        let mut sec=tx.prepare("SELECT DISTINCT t.section FROM threads t JOIN projects p ON p.k=t.p WHERE
          ((p.provider='codex' AND p.scope=?1) OR (p.provider='claude' AND p.scope=?2)) AND t.section<>''")?;
        for section in sec.query_map(params![scopes[0], scopes[1]], |r| r.get::<_, String>(0))? {
            sections.insert(section?);
        }
        let mut vis = tx.prepare("INSERT INTO visible VALUES (?1,?2,?3,?4,?5,?6,?7,?8)")?;
        let hidden: HashSet<_> = q.org.hidden.iter().filter_map(|k| group.get(k)).collect();
        let pinned: HashSet<_> = items
            .iter()
            .filter(|p| p.pinned || q.org.pins.contains(&p.k))
            .map(|p| &group[&p.k])
            .collect();
        for p in &items {
            if !p.section.is_empty() {
                sections.insert(p.section.clone());
            }
            let g = &group[&p.k];
            if (q.provider != "all" && q.provider != p.provider)
                || (!q.project.is_empty() && Some(g) != group.get(&q.project))
                || (q.mode == "hidden") != hidden.contains(g)
            {
                continue;
            }
            let head = by_key[g];
            let name = q
                .org
                .aliases
                .get(g)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&head.name);
            let pin = pinned.contains(g);
            let tag = group_tags
                .get(g.as_str())
                .is_some_and(|tags| tags.contains(q.tag.as_str()));
            let row = groups.entry(g.clone()).or_insert_with(|| ProjectRow {
                key: g.clone(),
                name: name.clone(),
                path: head.path.clone(),
                pinned: pin,
                ..Default::default()
            });
            row.apps.insert(p.provider.clone());
            row.members.push(p.k.clone());
            if (q.mode != "pinned" || pin)
                && (q.section.is_empty() || q.section == p.section)
                && (q.tag.is_empty() || tag)
                && q.days <= 0
            {
                empty_allowed.insert(g.clone());
            }
            vis.execute(params![
                p.k,
                g,
                name,
                p.provider,
                pin,
                p.section,
                group_text[g.as_str()].join(" ").to_lowercase(),
                tag
            ])?;
        }
        let recent: HashMap<_, _> = q
            .org
            .recent
            .iter()
            .enumerate()
            .rev()
            .map(|(i, s)| (s, i))
            .collect();
        let personal: HashSet<_> = q
            .org
            .pins
            .iter()
            .chain(q.org.aliases.keys())
            .chain(q.org.tags.keys())
            .chain(q.org.recent.iter())
            .collect();
        let mut add = tx.prepare("INSERT INTO personal VALUES (?1,?2,?3,?4,?5,?6)")?;
        for k in personal {
            let alias = q.org.aliases.get(k).map(String::as_str).unwrap_or("");
            let tags = q.org.tags.get(k).map(Vec::as_slice).unwrap_or_default();
            let extra = format!("{} {}", alias, tags.join(" ")).to_lowercase();
            add.execute(params![
                k,
                alias,
                extra,
                q.org.pins.contains(k),
                tags.contains(&q.tag),
                recent.get(k)
            ])?;
        }
    }
    let limit = if complete {
        i64::MAX as usize
    } else {
        q.limit.clamp(1, 10000)
    };
    let tree = !complete
        && q.text.trim().is_empty()
        && matches!(q.mode.as_str(), "browse" | "hidden" | "pinned");
    let needle = q.text.trim().to_lowercase();
    let tokens: Vec<_> = needle.split_whitespace().collect();
    // Only constant SQL fragments are assembled. FTS syntax and LIKE wildcards
    // from the user always remain literal search terms.
    use rusqlite::params_from_iter;
    use rusqlite::types::Value;
    let mut args = Vec::<Value>::new();
    let mut conditions = vec![if q.mode == "archive" {
        "t.archived=1"
    } else {
        "t.archived=0"
    }
    .to_owned()];
    if q.mode == "recent" {
        conditions.push("a.recent IS NOT NULL".into());
    }
    if q.mode == "pinned" {
        conditions.push("(v.pinned OR t.pinned OR a.pin)".into());
    }
    if !q.tag.is_empty() {
        conditions.push("(v.hastag OR a.hastag)".into());
    }
    if !q.section.is_empty() {
        args.push(q.section.clone().into());
        conditions.push(format!("(v.section=?{0} OR t.section=?{0})", args.len()));
    }
    if q.days > 0 {
        args.push(now.saturating_sub(q.days.saturating_mul(86400000)).into());
        conditions.push(format!("t.updated>=?{}", args.len()));
    }
    for word in &tokens {
        args.push((*word).to_string().into());
        let i = args.len();
        let mut cond =
            format!("instr(t.hay,?{i})>0 OR instr(v.extra,?{i})>0 OR instr(a.extra,?{i})>0");
        if word.chars().any(char::is_alphanumeric) {
            args.push(format!("\"{}\"*", word.replace('"', "\"\"")).into());
            cond.push_str(&format!(
                " OR t.rowid IN (SELECT rowid FROM words WHERE words MATCH ?{})",
                args.len()
            ));
        }
        conditions.push(format!("({cond})"));
    }
    let base = format!(
        " FROM visible v JOIN threads t ON t.p=v.p LEFT JOIN personal a ON a.k=t.k WHERE {}",
        conditions.join(" AND ")
    );
    let mut results = Vec::<Row>::new();
    let mut projects = Vec::new();
    let mut map = None;
    let total;
    const COLUMNS:&str="t.k,coalesce(nullif(a.alias,''),t.title),v.display,v.g,v.provider,t.branch,t.cwd,t.updated,t.archived,
        (t.pinned OR coalesce(a.pin,0)),coalesce(nullif(t.section,''),v.section),v.extra,a.extra,t.title";
    let read = |r: &rusqlite::Row<'_>| -> DbResult<Row> {
        let mut row = Row {
            key: r.get(0)?,
            title: r.get(1)?,
            project: r.get(2)?,
            project_key: r.get(3)?,
            provider: r.get(4)?,
            branch: r.get(5)?,
            path: r.get(6)?,
            updated: r.get(7)?,
            archived: r.get(8)?,
            pinned: r.get(9)?,
            section: r.get(10)?,
            reason: String::new(),
        };
        if !tokens.is_empty() {
            let extra = r.get::<_, String>(11)?;
            let personal = r.get::<_, Option<String>>(12)?.unwrap_or_default();
            let original = r.get::<_, String>(13)?;
            row.reason = [
                ("Title", &original),
                ("Project", &row.project),
                ("Branch", &row.branch),
                ("Path", &row.path),
                ("Alias or tag", &personal),
                ("Project", &extra),
            ]
            .iter()
            .find(|(_, field)| {
                tokens
                    .iter()
                    .any(|word| field.to_lowercase().contains(*word))
            })
            .map(|(label, _)| label.to_string())
            .unwrap_or_else(|| "Indexed words".into());
        }
        Ok(row)
    };
    if tree {
        let mut counts = tx.prepare(&format!(
            "SELECT v.g,count(*),max(t.updated){base} GROUP BY v.g"
        ))?;
        for stat in counts.query_map(params_from_iter(args.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, usize>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })? {
            let (g, n, latest) = stat?;
            if let Some(p) = groups.get_mut(&g) {
                p.count = n;
                p.updated = latest;
            }
        }
        projects = groups
            .into_values()
            .filter(|p| p.count > 0 || empty_allowed.contains(&p.key))
            .collect();
        total = projects.iter().map(|p| p.count).sum();
        projects.sort_by(|a, b| {
            let order = if q.sort == "name" {
                a.name.to_lowercase().cmp(&b.name.to_lowercase())
            } else {
                (a.count == 0)
                    .cmp(&(b.count == 0))
                    .then_with(|| b.updated.cmp(&a.updated))
            };
            order
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.key.cmp(&b.key))
        });
        projects.truncate(limit);
        let mut rows = tx.prepare(&format!(
            "SELECT {COLUMNS}{base} AND v.g=? ORDER BY t.updated DESC,t.k LIMIT ?"
        ))?;
        let mut remaining = limit;
        for (index, p) in projects.iter_mut().enumerate() {
            if remaining == 0
                || p.count == 0
                || !(q.expanded.contains(&p.key)
                    || (index < 2 && q.expanded.iter().any(|s| s == "*")))
            {
                continue;
            }
            let n = if q.all.contains(&p.key) {
                remaining
            } else {
                3.min(remaining)
            };
            let mut bound = args.clone();
            bound.push(p.key.clone().into());
            bound.push((n as i64).into());
            p.threads = rows
                .query_map(params_from_iter(bound), &read)?
                .collect::<DbResult<_>>()?;
            remaining -= p.threads.len();
        }
    } else if q.mode == "map" {
        // Runs and side chats follow a parent that passes the filters, whatever their
        // own project, section, tag or hidden state. Other rows pass on their own.
        tx.execute_batch(
            "DROP TABLE IF EXISTS temp.mapped;
             CREATE TEMP TABLE mapped(k TEXT PRIMARY KEY,schedule TEXT);",
        )?;
        tx.execute(
            &format!(
                "INSERT INTO mapped(k) WITH RECURSIVE followers(k,parent) AS (
                   SELECT r.k,s.parent FROM runs r JOIN schedules s ON s.k=r.schedule
                   UNION ALL SELECT child,parent FROM links WHERE kind='side'),
                 shown(k) AS (SELECT t.k{base} UNION
                   SELECT f.k FROM shown JOIN followers f ON f.parent=shown.k
                   JOIN threads t ON t.k=f.k WHERE t.archived=0)
                 SELECT k FROM shown"
            ),
            params_from_iter(args.iter()),
        )?;
        tx.execute(
            "UPDATE mapped SET schedule=(SELECT r.schedule FROM runs r
             JOIN schedules s ON s.k=r.schedule JOIN mapped m ON m.k=s.parent WHERE r.k=mapped.k)",
            [],
        )?;
        // A follower's project can be missing from the visible ones.
        let base = " FROM mapped m JOIN threads t ON t.k=m.k JOIN (
               SELECT p.k p,p.provider provider,coalesce(v.g,p.k) g,
                 coalesce(v.display,p.name) display,coalesce(v.section,p.section) section,coalesce(v.extra,'') extra
               FROM projects p LEFT JOIN visible v ON v.p=p.k) v ON v.p=t.p
             LEFT JOIN personal a ON a.k=t.k";
        let mut schedules = BTreeMap::<String, MapSchedule>::new();
        let mut attached = tx.prepare(
            "SELECT k,name,parent FROM schedules WHERE k IN (SELECT schedule FROM mapped)",
        )?;
        for schedule in attached.query_map([], |r| {
            Ok(MapSchedule {
                key: r.get(0)?,
                name: r.get(1)?,
                parent: r.get(2)?,
                count: 0,
                runs: vec![],
            })
        })? {
            let schedule = schedule?;
            schedules.insert(schedule.key.clone(), schedule);
        }

        let (first, last) = range_bounds(tx, &q.range, now)?;
        let args: Vec<Value> = vec![first.into(), last.into()];
        let active = "EXISTS(SELECT 1 FROM activity d WHERE d.k=t.k AND d.day BETWEEN ?1 AND ?2)";
        total = tx.query_row(
            &format!("SELECT count(*){base} WHERE {active}"),
            params_from_iter(args.iter()),
            |r| r.get(0),
        )?;
        let mut rows = tx.prepare(&format!(
            "SELECT {COLUMNS}{base} WHERE {active} AND m.schedule IS NULL
             ORDER BY t.updated DESC,t.k LIMIT ?3"
        ))?;
        let mut bound = args.clone();
        bound.push((limit as i64).into());
        results = rows
            .query_map(params_from_iter(bound), &read)?
            .collect::<DbResult<_>>()?;
        let mut runs = tx.prepare(&format!(
            "SELECT {COLUMNS},m.schedule{base} WHERE {active} AND m.schedule IS NOT NULL
             ORDER BY t.updated DESC,t.k"
        ))?;
        let mut schedule_of = HashMap::<String, String>::new();
        for run in runs.query_map(params_from_iter(args.iter()), |r| {
            Ok((read(r)?, r.get::<_, String>(14)?))
        })? {
            let (row, k) = run?;
            if let Some(schedule) = schedules.get_mut(&k) {
                schedule.count += 1;
                schedule_of.insert(row.key.clone(), k);
                if complete || schedule.count <= LISTED_RUNS {
                    results.push(row);
                }
            }
        }
        schedules.retain(|_, s| s.count > 0);
        let parents: HashSet<_> = schedules.values().map(|s| s.parent.clone()).collect();

        let shown: HashSet<_> = results.iter().map(|r| r.key.clone()).collect();
        let mut recorded = tx.prepare(
            "SELECT l.parent,l.child,l.kind FROM links l JOIN mapped m ON m.k=l.parent
             ORDER BY l.parent,l.child",
        )?;
        let mut links = recorded
            .query_map([], |r| {
                Ok(MapLink {
                    parent: r.get(0)?,
                    child: r.get(1)?,
                    kind: r.get(2)?,
                })
            })?
            .collect::<DbResult<Vec<_>>>()?;
        links.retain(|l| shown.contains(&l.parent) || shown.contains(&l.child));
        let others: BTreeSet<_> = links
            .iter()
            .flat_map(|l| [&l.parent, &l.child])
            .chain(&parents)
            .filter(|k| !shown.contains(*k))
            .collect();
        // The other end must pass the filters or follow a conversation that does.
        let mut find = tx.prepare(&format!("SELECT {COLUMNS},{active}{base} WHERE t.k=?3"))?;
        let mut connected = Vec::<(Row, bool)>::new();
        for k in others {
            let mut bound = args.clone();
            bound.push(k.clone().into());
            let found = find.query_row(params_from_iter(bound), |r| {
                Ok((read(r)?, r.get::<_, bool>(14)?))
            });
            connected.extend(found.optional()?);
        }
        // A schedule is only drawn beside its parent, so parents are never left out.
        connected.sort_by_key(|(r, _)| {
            let optional = !parents.contains(&r.key);
            (optional, std::cmp::Reverse(r.updated), r.key.clone())
        });
        let room = limit.max(parents.len());
        let omitted_connected = connected.len().saturating_sub(room);
        connected.truncate(room);
        let mut faded = Vec::new();
        for (row, in_range) in connected {
            if !in_range {
                faded.push(row.key.clone());
            }
            results.push(row);
        }
        let present: HashSet<_> = results.iter().map(|r| &r.key).collect();
        links.retain(|l| present.contains(&l.parent) && present.contains(&l.child));
        for row in &results {
            let schedule = schedule_of.get(&row.key);
            if let Some(schedule) = schedule.and_then(|k| schedules.get_mut(k)) {
                schedule.runs.push(row.key.clone());
            }
        }
        map = Some(MapData {
            links,
            schedules: schedules.into_values().collect(),
            faded,
            omitted_connected,
        });
    } else {
        total = tx.query_row(
            &format!("SELECT count(*){base}"),
            params_from_iter(args.iter()),
            |r| r.get(0),
        )?;
        let order = if matches!(q.mode.as_str(), "recent" | "quick")
            && tokens.is_empty()
            && q.sort == "relevance"
        {
            "(a.recent IS NULL),a.recent,t.updated DESC".to_owned()
        } else if q.sort == "name" {
            "coalesce(nullif(a.alias,''),t.title) COLLATE NOCASE,t.updated DESC".into()
        } else if q.sort == "activity" || tokens.is_empty() {
            "t.updated DESC".into()
        } else {
            args.push(needle.clone().into());
            let i = args.len();
            let fts = tokens
                .iter()
                .filter(|w| w.chars().any(char::is_alphanumeric))
                .map(|w| format!("\"{}\"*", w.replace('"', "\"\"")))
                .collect::<Vec<_>>()
                .join(" AND ");
            let words = if fts.is_empty() {
                "".into()
            } else {
                args.push(fts.into());
                format!(
                    "WHEN t.rowid IN (SELECT rowid FROM words WHERE words MATCH ?{}) THEN 2 ",
                    args.len()
                )
            };
            format!("CASE WHEN lower(t.title)=?{i} OR lower(v.display)=?{i} OR lower(a.alias)=?{i} THEN 0
                WHEN instr(lower(t.title),?{i})=1 OR instr(lower(v.display),?{i})=1 OR instr(lower(a.alias),?{i})=1 THEN 1
                {words}ELSE 3 END,t.updated DESC")
        };
        args.push((limit as i64).into());
        let mut rows = tx.prepare(&format!(
            "SELECT {COLUMNS}{base} ORDER BY {order},t.k LIMIT ?{}",
            args.len()
        ))?;
        results = rows
            .query_map(params_from_iter(args.iter()), &read)?
            .collect::<DbResult<_>>()?;
        if q.mode == "desk" && !complete {
            // Bind the final page as one parameter. Neither filtering nor the
            // limit should pull in a neighbour or a scheduled run.
            let keys: Vec<_> = results.iter().map(|row| &row.key).collect();
            let shown = serde_json::to_string(&keys)
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
            let mut recorded = tx.prepare(
                "WITH shown(k) AS MATERIALIZED (SELECT value FROM json_each(?1))
                 SELECT parent,child,kind FROM links
                 WHERE parent IN shown AND child IN shown ORDER BY parent,child",
            )?;
            let links = recorded
                .query_map([shown], |r| {
                    Ok(MapLink {
                        parent: r.get(0)?,
                        child: r.get(1)?,
                        kind: r.get(2)?,
                    })
                })?
                .collect::<DbResult<_>>()?;
            map = Some(MapData {
                links,
                schedules: vec![],
                faded: vec![],
                omitted_connected: 0,
            });
        }
    }
    Ok(Page {
        notes: project_notes::targets(&items, &q.org, q.by_app),
        noted: HashSet::new(),
        projects,
        results,
        total,
        choices,
        sections,
        sources,
        map,
        scope: scope_key(scopes),
    })
}
