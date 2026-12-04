import { router, usePoll } from '@inertiajs/react';
import { ArrowDownLeft, ArrowUpRight, ChevronRight, Download, Search } from 'lucide-react';
import { Fragment, useEffect, useRef, useState } from 'react';

import { StatusMark, type Tone } from '@/components/status-pill';
import { Button } from '@/components/ui/button';
import AppLayout, { PageHeader } from '@/layouts/AppLayout';
import { cn } from '@/lib/utils';

type Direction = 'incoming' | 'outgoing';
type Status = 'delivered' | 'deferred' | 'bounced' | 'expired' | 'rejected' | 'queued';
type Period = '24h' | '7d' | '30d';
type StatusFilter = 'delivered' | 'deferred' | 'bounced' | 'rejected';

interface LogRow {
    key: string;
    at: string;
    direction: Direction;
    from: string | null;
    to: string | null;
    subject: string | null;
    status: Status;
    queueId: string | null;
    reply: string | null;
    attempts: number | null;
    receivedFrom: string | null;
    deliveredTo: string | null;
    signedInAs: string | null;
    checks: string | null;
    spam: string | null;
    size: number | null;
}

interface Filters {
    q: string;
    domain: string | null;
    period: Period;
    direction: Direction | null;
    status: StatusFilter | null;
}

interface Props {
    rows: LogRow[];
    total: number;
    limit: number;
    domains: string[];
    filters: Filters;
}

const STATUS: Record<Status, { label: string; tone: Tone }> = {
    delivered: { label: 'Delivered', tone: 'ok' },
    deferred: { label: 'Deferred', tone: 'warn' },
    bounced: { label: 'Bounced', tone: 'bad' },
    expired: { label: 'Gave up', tone: 'bad' },
    rejected: { label: 'Rejected', tone: 'bad' },
    queued: { label: 'In queue', tone: 'neutral' },
};

const PERIODS: { id: Period; label: string }[] = [
    { id: '24h', label: 'Last 24 hours' },
    { id: '7d', label: 'Last 7 days' },
    { id: '30d', label: 'Last 30 days' },
];

const DIRECTIONS: { id: Direction | null; label: string }[] = [
    { id: null, label: 'All' },
    { id: 'incoming', label: 'In' },
    { id: 'outgoing', label: 'Out' },
];

const STATUSES: { id: StatusFilter | null; label: string }[] = [
    { id: null, label: 'Any status' },
    { id: 'delivered', label: 'Delivered' },
    { id: 'deferred', label: 'Deferred' },
    { id: 'bounced', label: 'Bounced' },
    { id: 'rejected', label: 'Rejected' },
];

const CLEARED: Filters = { q: '', domain: null, period: '24h', direction: null, status: null };

/** Only the filters that differ from the defaults, so URLs stay short and shareable. */
function query(filters: Filters): Record<string, string> {
    const params: Record<string, string> = {};
    if (filters.q.trim()) params.q = filters.q.trim();
    if (filters.domain) params.domain = filters.domain;
    if (filters.period !== '24h') params.period = filters.period;
    if (filters.direction) params.direction = filters.direction;
    if (filters.status) params.status = filters.status;
    return params;
}

function time(iso: string): string {
    const at = new Date(iso);
    const clock = at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
    if (at.toDateString() === new Date().toDateString()) {
        return clock;
    }
    return `${at.toLocaleDateString([], { day: 'numeric', month: 'short' })}, ${clock}`;
}

function size(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
    return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export default function LogsIndex({ rows, total, limit, domains, filters }: Props) {
    const [search, setSearch] = useState(filters.q);
    const [open, setOpen] = useState<string | null>(null);
    const filtered = JSON.stringify(query(filters)) !== '{}';

    usePoll(30_000, { only: ['rows', 'total'] });

    const apply = (change: Partial<Filters>) => {
        router.get('/logs', query({ ...filters, ...change }), {
            preserveState: true,
            preserveScroll: true,
            replace: true,
        });
    };

    // Search as you type, once typing pauses.
    const first = useRef(true);
    useEffect(() => {
        if (first.current) {
            first.current = false;
            return;
        }
        const timer = setTimeout(() => apply({ q: search }), 300);
        return () => clearTimeout(timer);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [search]);

    const exportUrl = `/logs/export?${new URLSearchParams(query(filters)).toString()}`;

    return (
        <AppLayout title="Logs">
            <PageHeader
                title="Logs"
                description="Every message in and out, newest first. Kept for 30 days."
                actions={
                    <Button variant="outline" asChild>
                        <a href={exportUrl}>
                            <Download aria-hidden />
                            Export CSV
                        </a>
                    </Button>
                }
            />

            <div className="flex flex-col gap-3">
                <div className="flex flex-wrap items-center gap-3">
                    <label className="flex h-[34px] w-[260px] items-center gap-2 rounded-md border bg-card px-2.5 text-muted-foreground">
                        <Search className="size-3.5" aria-hidden />
                        <span className="sr-only">Search logs</span>
                        <input
                            type="search"
                            value={search}
                            onChange={(event) => setSearch(event.target.value)}
                            placeholder="Search address, subject or queue ID"
                            className="w-full bg-transparent text-[13px] text-foreground outline-none"
                        />
                    </label>
                    <label className="sr-only" htmlFor="domain-filter">
                        Domain
                    </label>
                    <select
                        id="domain-filter"
                        value={filters.domain ?? ''}
                        onChange={(event) => apply({ domain: event.target.value || null })}
                        className="h-[34px] rounded-md border border-input bg-card px-2.5 text-[13px]"
                    >
                        <option value="">All domains</option>
                        {domains.map((d) => (
                            <option key={d} value={d}>
                                {d}
                            </option>
                        ))}
                    </select>
                    <label className="sr-only" htmlFor="period-filter">
                        Period
                    </label>
                    <select
                        id="period-filter"
                        value={filters.period}
                        onChange={(event) => apply({ period: event.target.value as Period })}
                        className="h-[34px] rounded-md border border-input bg-card px-2.5 text-[13px]"
                    >
                        {PERIODS.map((p) => (
                            <option key={p.id} value={p.id}>
                                {p.label}
                            </option>
                        ))}
                    </select>
                    <Segments
                        label="Direction"
                        options={DIRECTIONS}
                        value={filters.direction}
                        onPick={(direction) => apply({ direction })}
                    />
                    <Segments
                        label="Status"
                        options={STATUSES}
                        value={filters.status}
                        onPick={(status) => apply({ status })}
                    />
                </div>

                <div className="overflow-x-auto rounded-lg border bg-card">
                    <table className="w-full border-collapse text-left">
                        <thead className="text-xs text-muted-foreground">
                            <tr className="border-b">
                                <th className="h-9 w-8 px-3">
                                    <span className="sr-only">Details</span>
                                </th>
                                <th className="h-9 px-3 font-medium">Time</th>
                                <th className="h-9 px-3 font-medium">Direction</th>
                                <th className="h-9 px-3 font-medium">From</th>
                                <th className="h-9 px-3 font-medium">To</th>
                                <th className="h-9 px-3 font-medium">Subject</th>
                                <th className="h-9 px-3 font-medium">Status</th>
                            </tr>
                        </thead>
                        <tbody>
                            {rows.map((row) => {
                                const expanded = open === row.key;
                                return (
                                    <Fragment key={row.key}>
                                        <tr
                                            className={cn(
                                                'cursor-pointer border-b last:border-b-0 hover:bg-muted/40',
                                                expanded && 'bg-muted/40',
                                            )}
                                            onClick={() => setOpen(expanded ? null : row.key)}
                                        >
                                            <td className="px-3">
                                                <button
                                                    type="button"
                                                    aria-expanded={expanded}
                                                    aria-label={`Details of the message to ${row.to ?? 'nobody'}`}
                                                    className="flex text-muted-foreground"
                                                >
                                                    <ChevronRight
                                                        className={cn(
                                                            'size-4 transition-transform',
                                                            expanded && 'rotate-90',
                                                        )}
                                                        aria-hidden
                                                    />
                                                </button>
                                            </td>
                                            <td className="h-11 px-3 text-[13px] whitespace-nowrap tabular-nums">
                                                {time(row.at)}
                                            </td>
                                            <td className="px-3 text-[13px] text-muted-foreground">
                                                <span className="inline-flex items-center gap-1.5">
                                                    {row.direction === 'incoming' ? (
                                                        <ArrowDownLeft className="size-3.5" aria-hidden />
                                                    ) : (
                                                        <ArrowUpRight className="size-3.5" aria-hidden />
                                                    )}
                                                    {row.direction === 'incoming' ? 'In' : 'Out'}
                                                </span>
                                            </td>
                                            <td className="max-w-[220px] truncate px-3 font-mono text-[13px]">
                                                {row.from ?? <Empty />}
                                            </td>
                                            <td className="max-w-[220px] truncate px-3 font-mono text-[13px]">
                                                {row.to ?? <Empty />}
                                            </td>
                                            <td className="max-w-[280px] truncate px-3 text-[13px]">
                                                {row.subject ?? <Empty />}
                                            </td>
                                            <td className="px-3">
                                                <StatusMark tone={STATUS[row.status].tone}>
                                                    {STATUS[row.status].label}
                                                </StatusMark>
                                            </td>
                                        </tr>
                                        {expanded && (
                                            <tr className="border-b bg-muted/40 last:border-b-0">
                                                <td />
                                                <td colSpan={6} className="px-3 pt-1 pb-4">
                                                    <Details row={row} />
                                                </td>
                                            </tr>
                                        )}
                                    </Fragment>
                                );
                            })}
                        </tbody>
                    </table>

                    {rows.length === 0 &&
                        (filtered ? (
                            <div className="flex flex-col items-center gap-2 px-4 py-10 text-center">
                                <span className="font-medium">No messages match these filters</span>
                                <span className="text-[13px] text-muted-foreground">
                                    Try a longer period, or clear the search.
                                </span>
                                <Button
                                    variant="outline"
                                    size="sm"
                                    className="mt-1"
                                    onClick={() => {
                                        setSearch('');
                                        apply(CLEARED);
                                    }}
                                >
                                    Clear filters
                                </Button>
                            </div>
                        ) : (
                            <div className="flex flex-col items-center gap-2 px-4 py-10 text-center">
                                <span className="font-medium">No mail in the last 24 hours</span>
                                <span className="text-[13px] text-muted-foreground">
                                    Messages show up here within a minute of the server handling them.
                                </span>
                            </div>
                        ))}
                </div>

                <div className="flex flex-wrap justify-between gap-2 text-xs text-muted-foreground">
                    <span className="tabular-nums">
                        {total > limit
                            ? `Showing the newest ${limit} of ${total}. Narrow the filters, or export them all.`
                            : `${total} ${total === 1 ? 'message' : 'messages'}`}
                    </span>
                    <span>Read from the mail server's logs every minute.</span>
                </div>
            </div>
        </AppLayout>
    );
}

function Empty() {
    return <span className="font-sans text-muted-foreground">none</span>;
}

function Segments<T extends string>({
    label,
    options,
    value,
    onPick,
}: {
    label: string;
    options: { id: T | null; label: string }[];
    value: T | null;
    onPick: (value: T | null) => void;
}) {
    return (
        <div role="group" aria-label={label} className="flex gap-1">
            {options.map((option) => (
                <button
                    key={option.label}
                    type="button"
                    aria-pressed={value === option.id}
                    onClick={() => onPick(option.id)}
                    className={cn(
                        'h-[30px] rounded-md px-2.5 text-[13px] text-muted-foreground hover:text-foreground',
                        value === option.id && 'bg-muted font-medium text-foreground',
                    )}
                >
                    {option.label}
                </button>
            ))}
        </div>
    );
}

function Details({ row }: { row: LogRow }) {
    const facts: { label: string; value: string | null; mono?: boolean }[] = [
        { label: 'Queue ID', value: row.queueId, mono: true },
        {
            label: 'Server reply',
            value: row.reply,
            mono: true,
        },
        {
            label: 'Attempts',
            value: row.attempts && row.attempts > 1 ? String(row.attempts) : null,
            mono: true,
        },
        { label: 'Received from', value: row.receivedFrom, mono: true },
        { label: 'Handed to', value: row.deliveredTo, mono: true },
        { label: 'Signed in as', value: row.signedInAs, mono: true },
        { label: 'Authentication', value: row.checks },
        { label: 'Spam filter', value: row.spam },
        { label: 'Size', value: row.size === null ? null : size(row.size), mono: true },
    ];

    return (
        <dl className="grid max-w-[900px] grid-cols-[140px_1fr] gap-x-4 gap-y-1.5 text-[13px]">
            {facts
                .filter((fact) => fact.value)
                .map((fact) => (
                    <Fragment key={fact.label}>
                        <dt className="text-muted-foreground">{fact.label}</dt>
                        <dd className={cn('break-words', fact.mono && 'font-mono text-[12.5px]')}>{fact.value}</dd>
                    </Fragment>
                ))}
        </dl>
    );
}
