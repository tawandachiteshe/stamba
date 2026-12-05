import { StatusMark } from '@/components/status-pill';
import { ago } from '@/lib/time';

export type InviteResult = 'added' | 'updated' | 'cancelled' | 'not_added' | 'ignored' | 'answered' | 'answer_failed';

export interface InviteRow {
    id: number;
    at: string;
    summary: string | null;
    starts: string | null;
    from: string | null;
    to: string;
    result: InviteResult;
    note: string | null;
}

const RESULT: Record<InviteResult, { label: string; tone: 'ok' | 'warn' | 'bad' | 'neutral'; note?: string }> = {
    added: { label: 'Tentative', tone: 'warn', note: 'Added; waiting for an answer' },
    updated: { label: 'Updated', tone: 'ok', note: 'The organiser changed it' },
    cancelled: { label: 'Cancelled', tone: 'neutral', note: 'Removed from the calendar' },
    not_added: { label: 'Not added', tone: 'neutral' },
    ignored: { label: 'Nothing to do', tone: 'neutral' },
    answered: { label: 'Answer sent', tone: 'ok' },
    answer_failed: { label: 'Answer not sent', tone: 'bad' },
};

export function InvitesLog({ invites, answersOn }: { invites: InviteRow[]; answersOn: boolean }) {
    return (
        <section className="flex max-w-[1040px] flex-col gap-3" aria-labelledby="invites-title">
            <div className="flex flex-wrap items-baseline justify-between gap-3">
                <h2 id="invites-title" className="text-base font-semibold">
                    Meeting invites
                </h2>
                <span className="text-[13px] text-muted-foreground">On for all mailboxes</span>
            </div>
            <p className="max-w-[720px] text-[13px] text-muted-foreground">
                An invite that reaches a mailbox is added to that person's Personal calendar as tentative within a
                minute, so it shows on every synced device. An update from the organiser changes it; a cancellation
                removes it. When the person accepts or declines in their calendar app, the organiser gets the answer by
                email from their address.
            </p>
            {!answersOn && (
                <p className="max-w-[720px] text-[13px] text-muted-foreground">
                    Answers aren't sent yet: the dashboard needs its own mailbox to send them. Set{' '}
                    <code className="font-mono text-[12.5px]">DASHBOARD_MAIL_LOGIN</code> and{' '}
                    <code className="font-mono text-[12.5px]">DASHBOARD_MAIL_PASSWORD</code>; answers given until then
                    are sent once it is.
                </p>
            )}

            {invites.length === 0 ? (
                <p className="text-[13px] text-muted-foreground">No invites yet.</p>
            ) : (
                <div className="overflow-x-auto rounded-lg border bg-card">
                    <table className="w-full text-[13.5px]">
                        <thead>
                            <tr className="border-b text-left text-xs text-muted-foreground">
                                <th className="h-9 px-3 font-medium">Received</th>
                                <th className="h-9 px-3 font-medium">Invite</th>
                                <th className="h-9 px-3 font-medium">From</th>
                                <th className="h-9 px-3 font-medium">Added for</th>
                                <th className="h-9 px-3 font-medium">Result</th>
                            </tr>
                        </thead>
                        <tbody>
                            {invites.map((invite) => {
                                const result = RESULT[invite.result];
                                return (
                                    <tr key={invite.id} className="border-b align-top last:border-b-0">
                                        <td className="px-3 py-2.5 whitespace-nowrap text-muted-foreground">
                                            {ago(invite.at)}
                                        </td>
                                        <td className="px-3 py-2.5">
                                            <div className="font-medium">{invite.summary ?? 'Untitled'}</div>
                                            {invite.starts && (
                                                <div className="text-xs text-muted-foreground">{invite.starts}</div>
                                            )}
                                        </td>
                                        <td className="px-3 py-2.5 font-mono text-[12.5px]">{invite.from ?? '–'}</td>
                                        <td className="px-3 py-2.5 font-mono text-[12.5px]">{invite.to}</td>
                                        <td className="px-3 py-2.5">
                                            <div className="flex flex-col gap-0.5">
                                                <StatusMark tone={result.tone}>{result.label}</StatusMark>
                                                {(invite.note ?? result.note) && (
                                                    <span className="text-xs text-muted-foreground">
                                                        {invite.note ?? result.note}
                                                    </span>
                                                )}
                                            </div>
                                        </td>
                                    </tr>
                                );
                            })}
                        </tbody>
                    </table>
                </div>
            )}
            <p className="max-w-[720px] text-xs text-muted-foreground">
                Only invites that pass the spam filter and DKIM are added, and only for people listed as attendees.
                Invites sent to an alias go to each mailbox behind it. Every addition is recorded in the audit log.
            </p>
        </section>
    );
}
