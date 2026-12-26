export function escapeHtml(value: unknown): string;
export function highlight(value: string, query: string): string;
export function moveFirst(items: string[], value: string, limit: number): string[];
export function toggle(items: string[], value: string): string[];
export function createWriter(save: (scope: string, prefs: string) => Promise<void>): (scope: string, prefs: string) => Promise<void>;
export function relativeAge(updated: number, now?: number, short?: boolean): string;
