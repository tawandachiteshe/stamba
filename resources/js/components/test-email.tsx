import { useForm, usePage } from '@inertiajs/react';

import { FieldError } from '@/components/field-error';
import { StatusMark } from '@/components/status-pill';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { DELIVERY, type DeliveryState } from '@/lib/delivery';
import { ago } from '@/lib/time';

export interface TestResult {
    to: string;
    at: string;
    status: 'queued' | 'submitted' | 'retrying' | 'failed';
    reply: string | null;
    log: {
        status: DeliveryState;
        reply: string | null;
        checks: string | null;
        spam: string | null;
    } | null;
}

/** Still worth checking back: accepted, but Logs hasn't said where it went yet. */
export function isSettling(test: TestResult | null): boolean {
    if (!test || test.status !== 'submitted') {
        return false;
    }
    const recent = Date.now() - new Date(test.at).getTime() < 3 * 60_000;

    return recent && (test.log === null || test.log.status === 'queued');
}

function seconds(ms: number): string {
    return `${(ms / 1000).toLocaleString(undefined, { maximumFractionDigits: 1 })} s`;
}

export function TestEmail({ senderId, last, host }: { senderId: number; last: TestResult | null; host: string }) {
    const form = useForm({ to: '' });
    const tookMs = usePage().flash.testTookMs;

    function submit(event: React.FormEvent) {
        event.preventDefault();
        form.post(`/sending/${senderId}/test-emails`, { preserveScroll: true });
    }

    return (
        <section className="flex flex-col gap-3">
            <h2 className="text-[15px] font-semibold">Send a test email</h2>
            <div className="flex flex-col gap-4 rounded-lg border bg-card px-4 py-4">
                <form onSubmit={submit} className="flex flex-wrap items-end gap-2">
                    <div className="flex min-w-[260px] flex-1 flex-col gap-1.5">
                        <Label htmlFor="test-to">Send test to</Label>
                        <Input
                            id="test-to"
                            type="email"
                            value={form.data.to}
                            onChange={(event) => form.setData('to', event.target.value)}
                            placeholder="you@gmail.com"
                            required
                            className="font-mono"
                            aria-invalid={form.errors.to ? true : undefined}
                        />
                    </div>
                    <Button type="submit" disabled={form.processing}>
                        {form.processing ? `Sending through ${host}…` : 'Send test'}
                    </Button>
                </form>
                <FieldError message={form.errors.to} />
                <p className="text-[13px] text-muted-foreground">
                    Sent as this sender, from its first From address. An address at Gmail or Outlook shows whether it
                    lands in the inbox.
                </p>

                {last && (
                    <dl className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-2 border-t pt-4 text-[14px]">
                        <dt className="text-muted-foreground">Last test</dt>
                        <dd>
                            To <span className="font-mono">{last.to}</span>, {ago(last.at)}
                        </dd>
                        <dt className="text-muted-foreground">Our server</dt>
                        <dd className="flex flex-col gap-0.5">
                            {last.status === 'failed' ? (
                                <StatusMark tone="bad">Not accepted</StatusMark>
                            ) : (
                                <StatusMark tone="ok">
                                    Accepted{typeof tookMs === 'number' ? ` in ${seconds(tookMs)}` : ''}
                                </StatusMark>
                            )}
                            {last.reply && (
                                <span className="font-mono text-[13px] text-muted-foreground">{last.reply}</span>
                            )}
                        </dd>
                        {last.status === 'submitted' && (
                            <>
                                <dt className="text-muted-foreground">Delivery</dt>
                                <dd className="flex flex-col gap-0.5">
                                    {last.log === null ? (
                                        <span className="text-muted-foreground">Waiting for the mail log…</span>
                                    ) : (
                                        <>
                                            <StatusMark tone={DELIVERY[last.log.status].tone}>
                                                {DELIVERY[last.log.status].label}
                                            </StatusMark>
                                            {last.log.reply && (
                                                <span className="font-mono text-[13px] break-all text-muted-foreground">
                                                    {last.log.reply}
                                                </span>
                                            )}
                                        </>
                                    )}
                                </dd>
                                {last.log?.checks && (
                                    <>
                                        <dt className="text-muted-foreground">Checks</dt>
                                        <dd>{last.log.checks}</dd>
                                    </>
                                )}
                            </>
                        )}
                    </dl>
                )}
            </div>
        </section>
    );
}
