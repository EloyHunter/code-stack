export const flagPath = '<path d="M5 21V4c5-4 9 4 15 0v10c-6 4-10-4-15 0"/>';
const paths: Record<string,string> = {
 desk:'<path d="M3 14 6 5a2 2 0 0 1 2-1.5h8a2 2 0 0 1 2 1.5l3 9v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M3 13h5l1.7 2.5h4.6L16 13h5M9 8h6"/>',
 eye:'<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12Z"/><circle cx="12" cy="12" r="3"/>',
 threads:'<path d="M7 4h14M7 12h14M7 20h14M3 4h.2M3 12h.2M3 20h.2"/>',
 note:'<path d="M4 6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v8l-6 6H6a2 2 0 0 1-2-2z"/><path d="M20 14h-4a2 2 0 0 0-2 2v4M8 9h8m-8 4h3"/>',
 flag:flagPath,
 agent:'<path d="M20 12a7 7 0 0 1-7 7H9l-5 3v-6a7 7 0 0 1-1-4V9a6 6 0 0 1 6-6h5"/><path d="m18 2 1.3 3.7L23 7l-3.7 1.3L18 12l-1.3-3.7L13 7l3.7-1.3z"/>',
 closepanel:'<rect x="3" y="4" width="18" height="16" rx="3"/><path d="M15 4v16m-8-11 3 3-3 3"/>',
 insert:'<path d="M6 17 17 6M7 6h10v10"/>',
 send:'<path d="M12 19V5m-6 6 6-6 6 6"/>',stop:'<rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor" stroke="none"/>',
 restore:'<path d="M4 4v6h6M4 10a8.5 8.5 0 1 1 0 5"/>',
 sidebar:'<rect x="3" y="4" width="18" height="16" rx="3"/><path d="M9 4v16"/>',
 search:'<circle cx="10.5" cy="10.5" r="7.25"/><path d="m16 16 5 5"/>',
 layers:'<path d="m12 3 10 5-10 5L2 8zM2 12.5l10 5 10-5M2 17l10 5 10-5"/>',
 grid:'<rect x="3" y="3" width="7" height="7" rx="1.6"/><rect x="14" y="3" width="7" height="7" rx="1.6"/><rect x="3" y="14" width="7" height="7" rx="1.6"/><rect x="14" y="14" width="7" height="7" rx="1.6"/>',
 clock:'<circle cx="12" cy="12" r="9"/><path d="M12 6v6l4 2"/>',
 pin:'<path d="M16.5 3.2 21 7.7l-2 2.1-1.3-.2-4 5.5-.1 3.8-8.4-8.4 3.8-.1 5.5-4-.2-1.2zM9.5 14.7l-6.8 6.8"/>',
 archive:'<rect x="3" y="4" width="18" height="4.7" rx="1.2"/><path d="M4.8 9v9a2 2 0 0 0 2 2h10.4a2 2 0 0 0 2-2V9m-10 4h5.5"/>',
 plus:'<path d="M5 12h14M12 5v14"/>', x:'<path d="m6 6 12 12M18 6 6 18"/>',
 sun:'<circle cx="12" cy="12" r="4"/><path d="M12 2v2m10 8h-2M12 22v-2M2 12h2m1-7 1.5 1.5m12.9 12.9-1.5-1.5M5 19l1.5-1.5M19 5l-1.5 1.5"/>',
 moon:'<path d="M21 14A9 9 0 0 1 10 3a9.1 9.1 0 1 0 11 11Z"/>',
 rocket:'<path d="M8 13C9 7 15 2.5 21 3c.5 6-4 12-10 13zM9 9H5l-3 4h6m7 2v4l-4 3v-6m-4 1c-2 0-3 1-3 4 3 0 4-1 4-3"/><circle cx="15.7" cy="8.3" r="1.4"/>',
 shapes:'<path d="M12 2 17 10H7z"/><circle cx="6" cy="17" r="3.8"/><rect x="14" y="13.5" width="7" height="7" rx="1"/>',
 flask:'<path d="M8.5 3h7m-6 0v7L4 18a2 2 0 0 0 1.7 3h12.6a2 2 0 0 0 1.7-3l-5.5-8V3M8 13h8"/>',
 bolt:'<path d="m13.4 2-10 12h7.4L10 22l10.5-12h-8z"/>',
 boltbox:'<rect x="2.5" y="4" width="19" height="16" rx="3"/><path d="m6.5 9 3 3-3 3m6 0h4"/>',
 sliders:'<path d="M3 7h4m5 0h9M3 17h9m5 0h4"/><circle cx="9.5" cy="7" r="2.5"/><circle cx="14.5" cy="17" r="2.5"/>',
 filter:'<path d="M3 6h18M6 12h12m-8 6h4"/>',
 sort:'<path d="M7 4v16m-4-4 4 4 4-4M17 20V4m-4 4 4-4 4 4"/>',
 down:'<path d="m6 9 6 6 6-6"/>', right:'<path d="m9 6 6 6-6 6"/>',arrow:'<path d="M5 19 19 5M6 5h13v13"/>',
 enter:'<path d="M20 5v10H4m5-5-5 5 5 5"/>', check:'<path d="m4 12 5 5L20 6"/>',
 bubble:'<path d="M20.7 11.6a8.7 8.7 0 0 1-8.8 8.4 9.3 9.3 0 0 1-4-.9L3 20.5l1.4-4.4a8.1 8.1 0 0 1-1.3-4.5A8.7 8.7 0 0 1 12 3.2a8.6 8.6 0 0 1 8.7 8.4Z"/>',
 branch:'<path d="M6 4v12m0 0c0-7 12-1 12-9"/><circle cx="18" cy="5" r="2.5"/><circle cx="6" cy="19" r="2.5"/>',
 bookmark:'<path d="M5 21V5q0-2 2-2h10q2 0 2 2v16l-7-4z"/>',
 calendar:'<rect x="3" y="5" width="18" height="16" rx="2"/><path d="M7 3v4m10-4v4M3 10h18"/>',
 map:'<path d="M8.5 7.5 15 6.5M7.5 9l3 7m1.8.2L17 9"/><circle cx="6" cy="7.5" r="2.7"/><circle cx="18" cy="6.5" r="3"/><circle cx="11.5" cy="18.5" r="2.5"/>',
 list:'<path d="M4 5h16M4 12h16M4 19h16"/>',
 folder:'<path d="M3 6q0-2 2-2h5l2 3h7q2 0 2 2v9q0 2-2 2H5q-2 0-2-2z"/>',
 trash:'<path d="M4 6h16M6 6l1 15h10l1-15M9 6V3h6v3m-5 4v7m4-7v7"/>'
};
const svg=(body:string,cls='')=>'<svg class="'+cls+'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'+body+'</svg>';
export const ic=(k:string,cls='')=>svg(paths[k] ?? paths.folder,cls);
export const logo=svg('<g stroke="none"><path fill="#1443ac" d="m1 16.5 11-5.7 11 5.7-11 6.1z"/><path fill="#2964de" stroke="var(--side)" stroke-width="1.1" d="m.3 12 11.7-6 11.7 6L12 18.3z"/><path fill="#5794fc" stroke="var(--side)" stroke-width="1.1" d="M.2 7.6 12 1l11.8 6.6L12 13.9z"/><path fill="#84b8ff" d="m1.4 7.6 10.6-6 4.8 2.7L6 10z"/></g>');
const codex=svg('<rect x="1" y="1" width="22" height="22" rx="6" fill="#4386e8" stroke="none"/><path stroke="#fff" stroke-width="2.1" d="m6 8 4 4-4 4m6 0h5.5"/>');
const claude=svg('<g stroke="#df7042" stroke-width="2.45">'+Array.from({length:12},(_,i)=>'<path transform="rotate('+(30*i-8)+' 12 12)" d="M12 12V'+[2,2.7,1.6,2.4][i%4]+'"/>').join('')+'</g>');
export const symbol=(s:string)=>s==='claude'?claude:s==='codex'?codex:ic('folder');
const art=[
 ['#7885ff','#4f4ee2','<circle cx="12" cy="12" r="6.6"/><ellipse cx="12" cy="12" rx="11.4" ry="3.6" transform="rotate(-34 12 12)"/>'],
 ['#22bba9','#078379','<path d="m3 14 5-6h5l-5 6zm8 2 5-6h5l-5 6z" stroke-width="1.3" fill="white"/>'],
 ['#feac50','#ee6c34','<path d="M4 20V6l8-2v14zm8-2 8 2V6l-8-2m-4.8 5.4L10 8.7M7 13l3-.8"/>'],
 ['#464958','#191c27','<path d="m3 19 9-15 9 15-9-5z" stroke-width="1.3" fill="white"/>'],
 ['#d284ee','#9655ce','<path d="M12 3v18M3 12h18M5.6 5.6l12.8 12.8m0-12.8L5.6 18.4" stroke-width="3.3"/>'],
 ['#549ff3','#256bc2','<path d="M3 9q3-4 9 0t9 0M3 15q3-4 9 0t9 0" stroke-width="2.5"/>'],
 ['#fa988a','#df526a','<rect x="4" y="4" width="16" height="16" rx="8"/><path d="M8 12h8m-4-4v8"/>'],
 ['#8fb870','#44835a','<path d="M5 18Q2 6 20 4q-1 18-15 14Zm0 0 9-8"/>'],
 ['#617187','#344257','<path d="M3 8h18v13H3zM8 8V4h8v4M3 12h18m-9-1v3"/>'],
 ['#f6c257','#d68623','<circle cx="12" cy="12" r="8"/><path d="m8 16 2-6 6-2-2 6z" fill="white"/>'],
 ['#998dfa','#6546cd','<path d="m6 5 12 7-12 7z" fill="white"/>'],
 ['#979eab','#636c7a',paths.folder]
];

function artIndex(key: string) {
  let hash = 0;
  for (const char of key) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  return hash % art.length;
}
/** Tile colors, moved to a free one while the palette still has unused colors. */
export function projectColors(keys: string[]) {
  const colors = new Map<string,string>(), used = new Set<number>();
  for (const key of [...new Set(keys)].sort()) {
    let index = artIndex(key);
    while (used.size < art.length && used.has(index)) index = (index + 1) % art.length;
    used.add(index);
    colors.set(key, art[index][0]);
  }
  return colors;
}
export function tile(key: string) {
  const [start, end, body] = art[artIndex(key)];
  return '<span class="tile" style="background:linear-gradient(145deg,' + start + ',' + end + ')">' + svg(body) + '</span>';
}
