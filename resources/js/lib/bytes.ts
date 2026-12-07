/** A size as people read it: `412 MB`, `1.3 GB`. */
export function bytes(count: number): string {
    if (count < 1024) return `${count} B`;
    if (count < 1024 ** 2) return `${Math.round(count / 1024)} KB`;
    if (count < 1024 ** 3) return `${Math.round(count / 1024 ** 2)} MB`;
    return `${(count / 1024 ** 3).toFixed(1)} GB`;
}
