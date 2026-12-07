import { type ReactNode } from 'react';

/**
 * A table with nothing in it: what the thing is for and the one action that fills it, or, when
 * filters hide every row, "No … match" and a way to clear them (States.dc.html).
 */
export function EmptyState({ title, children, action }: { title: string; children?: ReactNode; action?: ReactNode }) {
    return (
        <div className="flex flex-col items-start gap-2 rounded-lg border bg-card px-6 py-8">
            <p className="font-medium">{title}</p>
            {children && <p className="max-w-[60ch] text-[13px] text-muted-foreground">{children}</p>}
            {action && <div className="mt-1">{action}</div>}
        </div>
    );
}

/** The row a filtered table shows when nothing matches. */
export function NoMatchRow({ columns, title, onClear }: { columns: number; title: string; onClear: () => void }) {
    return (
        <tr>
            <td colSpan={columns} className="px-3 py-8">
                <div className="flex flex-col items-center gap-2 text-center">
                    <span className="font-medium">{title}</span>
                    <button
                        type="button"
                        onClick={onClear}
                        className="text-[13px] text-muted-foreground underline underline-offset-4 hover:text-foreground"
                    >
                        Clear filters
                    </button>
                </div>
            </td>
        </tr>
    );
}
