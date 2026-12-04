import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { PURPOSE_NAMES } from '@/components/dns';
import { StatusMark, type Tone } from '@/components/status-pill';
import AppLayout, { PageHeader } from '@/layouts/AppLayout';
import { ago } from '@/lib/time';

interface Stats {
    domains: number;
    domainsWithProblems: number;
    mailboxes: number;
    suspended: number;
    allocatedGb: number;
    planGb: number;
    deferred: number;
    sent: number;
    bounced: number;
}

interface DnsProblem {
    domain: string;
    failing: string[];
    hint: string | null;
    checkedAt: string | null;
}

type Outcome = 'signed_in_later' | 'still_failing' | 'no_such_mailbox';

interface FailedSignIn {
    lastTry: string;
    account: string;
    ip: string | null;
    protocol: string;
    tries: number;
    outcome: Outcome;
}

interface QueuedRow {
    key: string;
    from: string | null;
    to: string | null;
    reply: string | null;
    attempts: number | null;
    queueId: string | null;
}

interface Server {
    hostname: string;
    publicIp: string | null;
    provider: string | null;
    lastApplied: string | null;
    failedChanges: number;
}

interface Props {
    stats: Stats;
    problems: DnsProblem[];
    failedSignIns: FailedSignIn[];
    queue: QueuedRow[];
    server: Server | null;
}

const OUTCOMES: Record<Outcome, { label: string; tone: Tone }> = {
    signed_in_later: { label: 'Signed in later', tone: 'ok' },
    still_failing: { label: 'Still failing', tone: 'warn' },
    no_such_mailbox: { label: 'No such mailbox', tone: 'bad' },
};

function plural(n: number, one: string, many: string): string {
    return `${n} ${n === 1 ? one : many}`;
}

export default function Overview({ stats, problems, failedSignIns, queue, server }: Props) {
    const attention = problems.length + (stats.deferred > 0 ? 1 : 0);
    const today = new Date().toLocaleString([], {
        weekday: 'long',
        day: 'numeric',
        month: 'long',
        hour: '2-digit',
        minute: '2-digit',
    });
    const bouncedShare =
        stats.sent + stats.bounced > 0 ? ((stats.bounced / (stats.sent + stats.bounced)) * 100).toFixed(1) : null;

    return (
        <AppLayout title="Overview">
            <PageHeader
                title="Overview"
                description={`${today}. ${
                    attention === 0
                        ? 'Nothing needs attention.'
                        : `${plural(attention, 'thing needs', 'things need')} attention.`
                }`}
            />

            <div className="flex flex-col gap-6">
                <dl className="flex flex-col divide-y overflow-hidden rounded-lg border bg-card md:grid md:grid-cols-5 md:divide-x md:divide-y-0">
                    <Stat
                        label="Domains"
                        value={stats.domains}
                        note={
                            stats.domainsWithProblems > 0
                                ? `${stats.domainsWithProblems} with DNS problems`
                                : 'DNS checks out'
                        }
                    />
                    <Stat
                        label="Mailboxes"
                        value={stats.mailboxes}
                        note={stats.suspended > 0 ? `${stats.suspended} suspended` : 'None suspended'}
                    />
                    <Stat
                        label="Storage allocated"
                        value={
                            <>
                                {stats.allocatedGb}
                                <span className="text-sm font-normal text-muted-foreground"> / {stats.planGb} GB</span>
                            </>
                        }
                        note="Mailbox limits within domain plans"
                    />
                    <Stat
                        label="Mail queue"
                        value={stats.deferred}
                        note={stats.deferred > 0 ? 'Waiting to retry' : 'Nothing waiting'}
                    />
                    <Stat
                        label="Sent, last 24 h"
                        value={stats.sent}
                        note={stats.bounced > 0 ? `${stats.bounced} bounced, ${bouncedShare}%` : 'None bounced'}
                    />
                </dl>

                <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_340px]">
                    <div className="flex min-w-0 flex-col gap-6">
                        <Section title="Domains with DNS problems">
                            {problems.length === 0 ? (
                                <p className="px-4 py-3 text-[13px] text-muted-foreground">
                                    {stats.domains === 0 ? 'No domains yet.' : "Every domain's records check out."}
                                </p>
                            ) : (
                                <ul>
                                    {problems.map((problem) => (
                                        <li
                                            key={problem.domain}
                                            className="flex flex-wrap items-start justify-between gap-3 border-b px-4 py-3 last:border-b-0"
                                        >
                                            <div className="flex min-w-0 flex-col gap-0.5">
                                                <Link
                                                    href={`/domains/${problem.domain}/records`}
                                                    className="font-mono text-[13.5px] font-medium hover:underline"
                                                >
                                                    {problem.domain}
                                                </Link>
                                                <span className="text-[13px] text-muted-foreground">
                                                    {problem.checkedAt === null
                                                        ? 'Not checked yet.'
                                                        : (problem.hint ??
                                                          'Records differ from what this server needs.')}
                                                </span>
                                            </div>
                                            <div className="flex flex-wrap gap-1">
                                                {problem.failing.map((purpose) => (
                                                    <span
                                                        key={purpose}
                                                        className="inline-flex h-5 items-center rounded-[5px] bg-warning-bg px-1.5 text-[11.5px] font-medium text-warning"
                                                    >
                                                        {PURPOSE_NAMES[purpose] ?? purpose}
                                                    </span>
                                                ))}
                                            </div>
                                        </li>
                                    ))}
                                </ul>
                            )}
                        </Section>

                        <Section title="Failed sign-ins, last 24 h">
                            {failedSignIns.length === 0 ? (
                                <p className="px-4 py-3 text-[13px] text-muted-foreground">No failed sign-ins.</p>
                            ) : (
                                <div className="overflow-x-auto">
                                    <table className="w-full border-collapse text-left">
                                        <thead className="text-xs text-muted-foreground">
                                            <tr className="border-b">
                                                <th className="h-9 px-4 font-medium">Last try</th>
                                                <th className="h-9 px-3 font-medium">Account</th>
                                                <th className="h-9 px-3 font-medium">From</th>
                                                <th className="h-9 px-3 text-right font-medium">Tries</th>
                                                <th className="h-9 px-3 font-medium">Result</th>
                                            </tr>
                                        </thead>
                                        <tbody>
                                            {failedSignIns.map((row) => (
                                                <tr
                                                    key={`${row.account}|${row.ip}`}
                                                    className="border-b last:border-b-0"
                                                >
                                                    <td className="h-11 px-4 text-[13px] whitespace-nowrap">
                                                        {ago(row.lastTry)}
                                                    </td>
                                                    <td className="max-w-[240px] truncate px-3 font-mono text-[13px]">
                                                        {row.account || (
                                                            <span className="font-sans text-muted-foreground">
                                                                no username
                                                            </span>
                                                        )}
                                                    </td>
                                                    <td className="px-3 text-[13px]">
                                                        <span className="font-mono">{row.ip ?? 'unknown'}</span>
                                                        <span className="text-muted-foreground">
                                                            {' '}
                                                            over {row.protocol}
                                                        </span>
                                                    </td>
                                                    <td className="px-3 text-right font-mono text-[13px]">
                                                        {row.tries}
                                                    </td>
                                                    <td className="px-3">
                                                        <StatusMark tone={OUTCOMES[row.outcome].tone}>
                                                            {OUTCOMES[row.outcome].label}
                                                        </StatusMark>
                                                    </td>
                                                </tr>
                                            ))}
                                        </tbody>
                                    </table>
                                </div>
                            )}
                        </Section>
                    </div>

                    <div className="flex flex-col gap-6">
                        {server && (
                            <Section title="Server">
                                <dl className="grid grid-cols-[120px_1fr] gap-x-3 gap-y-2 px-4 py-3 text-[13px]">
                                    <dt className="text-muted-foreground">Host name</dt>
                                    <dd className="font-mono">{server.hostname}</dd>
                                    {server.publicIp && (
                                        <>
                                            <dt className="text-muted-foreground">Address</dt>
                                            <dd>
                                                <span className="font-mono">{server.publicIp}</span>
                                                {server.provider && (
                                                    <span className="text-muted-foreground"> at {server.provider}</span>
                                                )}
                                            </dd>
                                        </>
                                    )}
                                    <dt className="text-muted-foreground">Config changes</dt>
                                    <dd className="flex flex-col">
                                        <span>
                                            {server.lastApplied
                                                ? `Last applied ${ago(server.lastApplied)}`
                                                : 'None applied yet'}
                                        </span>
                                        {server.failedChanges > 0 && (
                                            <StatusMark tone="bad">
                                                {plural(server.failedChanges, 'failed', 'failed')} in 24 h
                                            </StatusMark>
                                        )}
                                    </dd>
                                </dl>
                            </Section>
                        )}

                        <Section
                            title="Queue"
                            action={
                                stats.deferred > 0 && (
                                    <Link
                                        href="/logs?period=7d&status=deferred"
                                        className="text-xs text-muted-foreground hover:text-foreground hover:underline"
                                    >
                                        All in Logs
                                    </Link>
                                )
                            }
                        >
                            {queue.length === 0 ? (
                                <p className="px-4 py-3 text-[13px] text-muted-foreground">
                                    Nothing is waiting to be delivered.
                                </p>
                            ) : (
                                <ul>
                                    {queue.map((row) => (
                                        <li
                                            key={row.key}
                                            className="flex flex-col gap-0.5 border-b px-4 py-3 last:border-b-0"
                                        >
                                            <div className="flex items-baseline justify-between gap-2">
                                                <span className="truncate font-mono text-[13px]">{row.to}</span>
                                                {row.attempts !== null && (
                                                    <span className="shrink-0 text-xs text-muted-foreground">
                                                        {plural(row.attempts, 'try', 'tries')}
                                                    </span>
                                                )}
                                            </div>
                                            {row.from && (
                                                <span className="truncate text-xs text-muted-foreground">
                                                    From <span className="font-mono">{row.from}</span>
                                                </span>
                                            )}
                                            {row.reply && (
                                                <span className="line-clamp-2 font-mono text-[12px] text-muted-foreground">
                                                    {row.reply}
                                                </span>
                                            )}
                                        </li>
                                    ))}
                                </ul>
                            )}
                        </Section>
                    </div>
                </div>
            </div>
        </AppLayout>
    );
}

function Stat({ label, value, note }: { label: string; value: ReactNode; note: string }) {
    return (
        <div className="flex flex-col gap-1 px-4 py-3">
            <dt className="text-xs text-muted-foreground">{label}</dt>
            <dd className="font-mono text-2xl font-semibold tabular-nums">{value}</dd>
            <dd className="text-xs text-muted-foreground">{note}</dd>
        </div>
    );
}

function Section({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
    return (
        <section className="overflow-hidden rounded-lg border bg-card" aria-label={title}>
            <header className="flex h-10 items-center justify-between border-b px-4">
                <h2 className="text-[13px] font-semibold">{title}</h2>
                {action}
            </header>
            {children}
        </section>
    );
}
