import type { ReactNode } from 'react';

import { cn } from '@/lib/utils';

/** Plain names for record purposes, as people know them from their DNS host. */
export const PURPOSE_NAMES: Record<string, string> = {
    mx: 'MX',
    spf: 'SPF',
    dkim: 'DKIM',
    dmarc: 'DMARC',
    autoconfig: 'Autoconfig',
    autodiscover: 'Autodiscover',
    caldav: 'CalDAV',
    carddav: 'CardDAV',
};

export function TypeTag({ type }: { type: string }) {
    return (
        <span className="inline-flex h-5 min-w-[46px] items-center justify-center rounded-[5px] border border-input px-1.5 font-mono text-[11.5px] font-medium">
            {type}
        </span>
    );
}

/** A flat table of DNS records: fixed columns, rows divided by rules, no nested boxes. */
export function RecordTable({ head, children }: { head: ReactNode; children: ReactNode }) {
    return (
        <div className="overflow-x-auto rounded-lg border bg-card">
            <table className="w-full border-collapse text-left">
                <thead className="text-xs text-muted-foreground">
                    <tr className="border-b">{head}</tr>
                </thead>
                <tbody>{children}</tbody>
            </table>
        </div>
    );
}

export function Th({ children, className }: { children?: ReactNode; className?: string }) {
    return <th className={cn('h-9 px-3 font-medium', className)}>{children}</th>;
}

export function Td({ children, className }: { children?: ReactNode; className?: string }) {
    return <td className={cn('px-3 py-3 align-top', className)}>{children}</td>;
}
