import { Link, router, useForm, usePage, usePoll } from '@inertiajs/react';
import { ArrowLeft } from 'lucide-react';
import { useEffect, useState } from 'react';

import { CodeSamples } from '@/components/code-samples';
import { CopyButton } from '@/components/copy-button';
import { FieldError } from '@/components/field-error';
import { FromAddresses, fullAddress } from '@/components/from-addresses';
import { StatusMark } from '@/components/status-pill';
import { isSettling, TestEmail, type TestResult } from '@/components/test-email';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogClose,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AppLayout, { PageHeader } from '@/layouts/AppLayout';
import { DELIVERY, type DeliveryState } from '@/lib/delivery';
import { ago } from '@/lib/time';

import { HealthMark, type SenderRow } from './Index';

interface RecentSend {
    key: string;
    at: string;
    to: string | null;
    subject: string | null;
    status: DeliveryState;
    reply: string | null;
    via: 'smtp' | 'api' | 'test';
}

const VIA: Record<RecentSend['via'], string> = { smtp: 'SMTP', api: 'API', test: 'Test' };

interface Credentials {
    senderId: number;
    login: string;
    password: string;
    apiKey: string;
}

interface Props {
    sender: SenderRow;
    recent: RecentSend[];
    lastTest: TestResult | null;
    smtpHost: string;
    apiUrl: string;
}

function isCredentials(value: unknown): value is Credentials {
    return typeof value === 'object' && value !== null && 'apiKey' in value && 'password' in value;
}

function day(iso: string): string {
    return new Date(iso).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric' });
}

function time(iso: string): string {
    return new Date(iso).toLocaleString('en-GB', {
        day: 'numeric',
        month: 'short',
        hour: '2-digit',
        minute: '2-digit',
    });
}

export default function SendingShow({ sender, recent, lastTest, smtpHost, apiUrl }: Props) {
    const flashed = usePage().flash.credentials;
    // Flash data arrives once; keep it on screen until the person says they've saved it.
    const [credentials, setCredentials] = useState<Credentials | null>(null);
    const [dialog, setDialog] = useState<'rotate' | 'revoke' | null>(null);

    useEffect(() => {
        if (isCredentials(flashed) && flashed.senderId === sender.id) {
            setCredentials(flashed);
        }
    }, [flashed, sender.id]);

    const revoked = sender.revokedAt !== null;
    const waiting = sender.server.state === 'applying' || isSettling(lastTest);
    // While the mail server applies a change or a test email is on its way, check back every
    // few seconds until it's done.
    const poll = usePoll(3_000, { only: ['sender', 'lastTest', 'recent'] }, { autoStart: false });
    useEffect(() => {
        if (waiting) {
            poll.start();
        } else {
            poll.stop();
        }
    }, [waiting]);

    return (
        <AppLayout title={sender.name}>
            <Link
                href="/sending"
                className="mb-3 inline-flex items-center gap-1 text-[13px] text-muted-foreground hover:text-foreground"
            >
                <ArrowLeft className="size-3.5" aria-hidden />
                Sending
            </Link>
            <PageHeader
                title={sender.name}
                description={sender.domain}
                actions={
                    !revoked && (
                        <>
                            <Button variant="outline" onClick={() => setDialog('rotate')}>
                                Rotate keys
                            </Button>
                            <Button variant="outline" className="text-danger" onClick={() => setDialog('revoke')}>
                                Revoke
                            </Button>
                        </>
                    )
                }
            />

            <div className="flex max-w-[860px] flex-col gap-8">
                {revoked ? (
                    <p className="rounded-lg border bg-card px-4 py-3 text-[14px]">
                        Revoked {ago(sender.revokedAt!)}. Its password and API key no longer work; its mail stays in
                        Logs.
                    </p>
                ) : (
                    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[14px]">
                        <HealthMark health={sender.health} />
                        <span className="text-muted-foreground">
                            {sender.health.state === 'passing' &&
                                'SPF, DKIM and DMARC pass, so mail from this sender should land in inboxes.'}
                            {sender.health.state === 'failing' && (
                                <>
                                    Mail from this sender may land in spam until{' '}
                                    <Link href="/domains" className="underline">
                                        {sender.domain}'s DNS
                                    </Link>{' '}
                                    is fixed.
                                </>
                            )}
                            {sender.health.state === 'not_checked' && `${sender.domain}'s DNS hasn't been checked yet.`}
                        </span>
                        {sender.server.state === 'applying' && (
                            <span className="text-muted-foreground">Applying on the mail server…</span>
                        )}
                        {sender.server.state === 'failed' && (
                            <StatusMark tone="bad">The mail server didn't apply the last change</StatusMark>
                        )}
                    </div>
                )}

                {credentials && <ShownOnce credentials={credentials} onSaved={() => setCredentials(null)} />}

                <section className="flex flex-col gap-3">
                    <h2 className="text-[15px] font-semibold">Connection</h2>
                    <dl className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-2.5 rounded-lg border bg-card px-4 py-4 text-[14px]">
                        <dt className="text-muted-foreground">SMTP server</dt>
                        <dd>
                            <span className="font-mono">{smtpHost}</span>, port <span className="font-mono">587</span>{' '}
                            with STARTTLS or <span className="font-mono">465</span> with TLS
                        </dd>
                        <dt className="text-muted-foreground">Username</dt>
                        <dd className="flex items-center gap-1">
                            <span className="font-mono">{sender.login}</span>
                            <CopyButton text={sender.login} accessibleName="Copy username" />
                        </dd>
                        <dt className="text-muted-foreground">Password</dt>
                        <dd>Set {day(sender.keysRotatedAt)}</dd>
                        <dt className="text-muted-foreground">API key</dt>
                        <dd>
                            <span className="font-mono">msk_live_…{sender.apiKeyLast4}</span>, created{' '}
                            {day(sender.keysRotatedAt)}
                        </dd>
                        <dt className="text-muted-foreground">API endpoint</dt>
                        <dd className="flex items-center gap-1">
                            <span className="font-mono">POST {apiUrl}</span>
                            <CopyButton text={apiUrl} accessibleName="Copy API endpoint" />
                        </dd>
                    </dl>
                </section>

                {!revoked && <TestEmail senderId={sender.id} last={lastTest} host={smtpHost} />}

                {!revoked && <Limits sender={sender} />}

                {!revoked && (
                    <CodeSamples
                        host={smtpHost}
                        login={sender.login}
                        from={sender.froms[0] ?? sender.login}
                        name={sender.name}
                        apiUrl={apiUrl}
                    />
                )}

                <section className="flex flex-col gap-3">
                    <div className="flex items-baseline justify-between">
                        <h2 className="text-[15px] font-semibold">Recent sends</h2>
                        <Link
                            href={`/logs?q=${encodeURIComponent(sender.login)}&period=30d`}
                            className="text-[13px] text-muted-foreground hover:text-foreground"
                        >
                            All in Logs
                        </Link>
                    </div>
                    {recent.length === 0 ? (
                        <p className="rounded-lg border bg-card px-4 py-6 text-[14px] text-muted-foreground">
                            Nothing sent in the last 30 days. Mail appears here within a minute of being sent.
                        </p>
                    ) : (
                        <div className="overflow-x-auto rounded-lg border bg-card">
                            <table className="w-full border-collapse text-left">
                                <thead className="text-xs text-muted-foreground">
                                    <tr className="border-b">
                                        <th className="h-9 px-3 font-medium">Time</th>
                                        <th className="h-9 px-3 font-medium">To</th>
                                        <th className="h-9 px-3 font-medium">Subject</th>
                                        <th className="h-9 px-3 font-medium">Via</th>
                                        <th className="h-9 px-3 font-medium">Status</th>
                                        <th className="h-9 px-3 font-medium">Detail</th>
                                    </tr>
                                </thead>
                                <tbody className="text-[13px]">
                                    {recent.map((r) => (
                                        <tr key={r.key} className="border-b align-top last:border-b-0">
                                            <td className="px-3 py-2.5 whitespace-nowrap">{time(r.at)}</td>
                                            <td className="px-3 py-2.5 font-mono">{r.to ?? ''}</td>
                                            <td className="max-w-[220px] truncate px-3 py-2.5">
                                                {r.subject ?? <span className="text-muted-foreground">No subject</span>}
                                            </td>
                                            <td className="px-3 py-2.5 text-muted-foreground">{VIA[r.via]}</td>
                                            <td className="px-3 py-2.5">
                                                <StatusMark tone={DELIVERY[r.status].tone}>
                                                    {DELIVERY[r.status].label}
                                                </StatusMark>
                                            </td>
                                            <td
                                                className="max-w-[260px] truncate px-3 py-2.5 text-muted-foreground"
                                                title={r.reply ?? undefined}
                                            >
                                                {r.reply ?? ''}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    )}
                </section>
            </div>

            <RotateKeys sender={sender} open={dialog === 'rotate'} onClose={() => setDialog(null)} />
            <RevokeSender sender={sender} open={dialog === 'revoke'} onClose={() => setDialog(null)} />
        </AppLayout>
    );
}

function ShownOnce({ credentials, onSaved }: { credentials: Credentials; onSaved: () => void }) {
    const rows = [
        { label: 'SMTP username', value: credentials.login },
        { label: 'SMTP password', value: credentials.password },
        { label: 'API key', value: credentials.apiKey },
    ];

    return (
        <section
            className="flex flex-col gap-3 rounded-lg border-2 border-warning bg-card px-4 py-4"
            aria-labelledby="shown-once"
        >
            <div>
                <h2 id="shown-once" className="text-[15px] font-semibold">
                    Copy these now
                </h2>
                <p className="text-[13px] text-muted-foreground">
                    Neither is shown again: the API key is kept only as a hash, and the password only encrypted for the
                    API to send with. If you lose them, rotate the keys.
                </p>
            </div>
            <dl className="grid grid-cols-[max-content_1fr_auto] items-center gap-x-4 gap-y-2 text-[14px]">
                {rows.map((row) => (
                    <div key={row.label} className="contents">
                        <dt className="text-muted-foreground">{row.label}</dt>
                        <dd className="font-mono break-all">{row.value}</dd>
                        <dd>
                            <CopyButton text={row.value} accessibleName={`Copy ${row.label}`} />
                        </dd>
                    </div>
                ))}
            </dl>
            <Button className="self-start" onClick={onSaved}>
                I've saved them
            </Button>
        </section>
    );
}

function Limits({ sender }: { sender: SenderRow }) {
    const form = useForm({ froms: sender.froms, limit_hour: sender.limitHour, limit_day: sender.limitDay });
    const [pending, setPending] = useState('');

    function submit(event: React.FormEvent) {
        event.preventDefault();
        const typed = fullAddress(pending, sender.domain);
        form.transform((data) => ({
            ...data,
            froms: typed && !data.froms.includes(typed) ? [...data.froms, typed] : data.froms,
        }));
        form.put(`/sending/${sender.id}`, { preserveScroll: true, onSuccess: () => setPending('') });
    }

    return (
        <section className="flex flex-col gap-3">
            <h2 className="text-[15px] font-semibold">Limits and From addresses</h2>
            <form onSubmit={submit} className="flex flex-col gap-5 rounded-lg border bg-card px-4 py-4">
                <div className="flex flex-wrap gap-6">
                    <div className="flex flex-col gap-1.5">
                        <Label htmlFor="limit-hour">Per hour</Label>
                        <Input
                            id="limit-hour"
                            type="number"
                            min={1}
                            max={10000}
                            value={form.data.limit_hour}
                            onChange={(event) => form.setData('limit_hour', Number(event.target.value))}
                            className="w-32 tabular-nums"
                        />
                        <FieldError message={form.errors.limit_hour} />
                    </div>
                    <div className="flex flex-col gap-1.5">
                        <Label htmlFor="limit-day">Per day</Label>
                        <Input
                            id="limit-day"
                            type="number"
                            min={1}
                            max={100000}
                            value={form.data.limit_day}
                            onChange={(event) => form.setData('limit_day', Number(event.target.value))}
                            className="w-32 tabular-nums"
                        />
                        <FieldError message={form.errors.limit_day} />
                    </div>
                </div>
                <div className="max-w-[480px]">
                    <FromAddresses
                        domain={sender.domain}
                        value={form.data.froms}
                        onChange={(froms) => form.setData('froms', froms)}
                        pending={pending}
                        onPendingChange={setPending}
                        error={form.errors.froms}
                    />
                </div>
                <p className="text-[13px] text-muted-foreground">
                    Mail with any other From address is refused by the server, over SMTP and over the API. Over the
                    limit, the server asks the app to try again later.
                </p>
                <Button
                    type="submit"
                    className="self-start"
                    disabled={form.processing || (!form.isDirty && !pending.trim())}
                >
                    Save
                </Button>
            </form>
        </section>
    );
}

function RotateKeys({ sender, open, onClose }: { sender: SenderRow; open: boolean; onClose: () => void }) {
    const [busy, setBusy] = useState(false);

    return (
        <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
            <DialogContent>
                <DialogHeader>
                    <DialogTitle>Rotate keys for {sender.name}?</DialogTitle>
                    <DialogDescription>
                        You get a new SMTP password and API key. The old API key stops working at once and the old
                        password within seconds, so update the app straight away.
                    </DialogDescription>
                </DialogHeader>
                <DialogFooter>
                    <DialogClose asChild>
                        <Button variant="outline">Cancel</Button>
                    </DialogClose>
                    <Button
                        disabled={busy}
                        onClick={() => {
                            setBusy(true);
                            router.post(
                                `/sending/${sender.id}/keys`,
                                {},
                                { preserveScroll: true, onFinish: () => setBusy(false), onSuccess: onClose },
                            );
                        }}
                    >
                        Rotate keys
                    </Button>
                </DialogFooter>
            </DialogContent>
        </Dialog>
    );
}

function RevokeSender({ sender, open, onClose }: { sender: SenderRow; open: boolean; onClose: () => void }) {
    const [busy, setBusy] = useState(false);

    return (
        <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
            <DialogContent>
                <DialogHeader>
                    <DialogTitle>Revoke {sender.name}?</DialogTitle>
                    <DialogDescription>
                        Its password and API key stop working, and {sender.login} can no longer sign in. This can't be
                        undone; to send again, create a new sender. Its mail stays in Logs.
                    </DialogDescription>
                </DialogHeader>
                <DialogFooter>
                    <DialogClose asChild>
                        <Button variant="outline">Cancel</Button>
                    </DialogClose>
                    <Button
                        variant="destructive"
                        disabled={busy}
                        onClick={() => {
                            setBusy(true);
                            router.delete(`/sending/${sender.id}`, { onFinish: () => setBusy(false) });
                        }}
                    >
                        Revoke
                    </Button>
                </DialogFooter>
            </DialogContent>
        </Dialog>
    );
}
