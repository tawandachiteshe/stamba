const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** "just now", "3 min ago", "2 h ago", "4 days ago". */
export function ago(iso: string, now: number = Date.now()): string {
    const elapsed = Math.max(0, now - new Date(iso).getTime());
    if (elapsed < MINUTE) {
        return 'just now';
    }
    if (elapsed < HOUR) {
        return `${Math.floor(elapsed / MINUTE)} min ago`;
    }
    if (elapsed < DAY) {
        return `${Math.floor(elapsed / HOUR)} h ago`;
    }
    const days = Math.floor(elapsed / DAY);

    return `${days} ${days === 1 ? 'day' : 'days'} ago`;
}
