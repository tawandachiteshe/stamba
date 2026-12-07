import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

/** Faster visits show nothing at all (States.dc.html). */
const SHOW_AFTER_MS = 300;
const ROWS = 6;

/**
 * Whether a visit to another page has been running for 300 ms. Reloads of the same page (polls,
 * filters, `only` reloads) keep showing the page they refresh.
 */
export function useSlowVisit(): boolean {
    const [slow, setSlow] = useState(false);

    useEffect(() => {
        let timer: ReturnType<typeof setTimeout> | undefined;
        const stopStart = router.on('start', (event) => {
            const visit = event.detail.visit;
            if (
                visit.method !== 'get' ||
                visit.only.length > 0 ||
                visit.async ||
                visit.prefetch ||
                visit.preserveState === true
            ) {
                return;
            }
            clearTimeout(timer);
            timer = setTimeout(() => setSlow(true), SHOW_AFTER_MS);
        });
        const stopFinish = router.on('finish', () => {
            clearTimeout(timer);
            setSlow(false);
        });

        return () => {
            clearTimeout(timer);
            stopStart();
            stopFinish();
        };
    }, []);

    return slow;
}

/** A page heading and table rows the height of real ones, so nothing jumps when the page arrives. */
export function PageSkeleton() {
    return (
        <div role="status" aria-label="Loading" className="animate-pulse">
            <div className="mb-6 flex flex-col gap-2">
                <div className="h-6 w-40 rounded bg-muted" />
                <div className="h-4 w-72 rounded bg-muted" />
            </div>
            <div className="rounded-lg border bg-card">
                <div className="flex h-9 items-center gap-6 border-b px-3">
                    <div className="h-3 w-20 rounded bg-muted" />
                    <div className="h-3 w-16 rounded bg-muted" />
                    <div className="h-3 w-24 rounded bg-muted" />
                </div>
                {Array.from({ length: ROWS }, (_, row) => (
                    <div key={row} className="flex h-[46px] items-center gap-6 border-b px-3 last:border-b-0">
                        <div className="h-3.5 w-56 rounded bg-muted" />
                        <div className="h-3.5 w-24 rounded bg-muted" />
                        <div className="h-3.5 w-16 rounded bg-muted" />
                    </div>
                ))}
            </div>
        </div>
    );
}
