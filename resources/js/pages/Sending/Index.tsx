import { Link, useForm } from '@inertiajs/react';
import { Plus } from 'lucide-react';
import { useEffect, useState } from 'react';

import { FieldError } from '@/components/field-error';
import { FromAddresses, fullAddress } from '@/components/from-addresses';
import { StatusMark } from '@/components/status-pill';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Sheet, SheetClose, SheetContent, SheetDescription, SheetTitle } from '@/components/ui/sheet';
import { EmptyState } from '@/components/empty-state';
import AppLayout, { PageHeader } from '@/layouts/AppLayout';
import { ago } from '@/lib/time';
import { cn } from '@/lib/utils';

export type Health = { state: 'not_checked' } | { state: 'passing' } | { state: 'failing'; purposes: string[] };
export type ServerState = { state: 'ready' } | { state: 'applying' } | { state: 'failed'; message: string | null };

export interface SenderRow {
    id: number;
    name: string;
    domain: string;
    login: string;
    froms: string[];
    health: Health;
    sent24h: number;
    limitHour: number;
    limitDay: number;
    lastUsedAt: string | null;
    revokedAt: string | null;
    apiKeyLast4: string;
    keysRotatedAt: string;
    server: ServerState;
}

interface Props {
    senders: SenderRow[];
    domains: string[];
    limitPresets: number[];
}

export function HealthMark({ health }: { health: Health }) {
    switch (health.state) {
        case 'passing':
            return <StatusMark tone="ok">Passing</StatusMark>;
        case 'not_checked':
            return <StatusMark tone="neutral">Not checked</StatusMark>;
        case 'failing':
            return <StatusMark tone="bad">{health.purposes.map((p) => p.toUpperCase()).join(', ')} failing</StatusMark>;
    }
}

export default function SendingIndex({ senders, domains, limitPresets }: Props) {
    const [creating, setCreating] = useState(false);

    return (
        <AppLayout title="Sending">
            <PageHeader
                title="Sending"
                description="A sender is one app or website that sends mail through this server. Each has its own SMTP login and API key, so you can revoke one without touching anyone's mailbox."
                actions={
                    domains.length > 0 && (
                        <Button onClick={() => setCreating(true)}>
                            <Plus className="size-4" aria-hidden />
                            New sender
                        </Button>
                    )
                }
            />

            {senders.length === 0 ? (
                <EmptyState
                    title="No senders yet"
                    action={
                        domains.length > 0 ? (
                            <Button onClick={() => setCreating(true)}>
                                <Plus className="size-4" aria-hidden />
                                New sender
                            </Button>
                        ) : (
                            <Button asChild variant="outline">
                                <Link href="/domains">Go to Domains</Link>
                            </Button>
                        )
                    }
                >
                    {domains.length === 0
                        ? 'Add a domain first. A sender sends as addresses on one of your domains.'
                        : 'Create one for each website form, shop or app that sends mail, so each can be limited and revoked on its own.'}
                </EmptyState>
            ) : (
                <div className="overflow-x-auto rounded-lg border bg-card">
                    <table className="w-full border-collapse text-left">
                        <thead className="text-xs text-muted-foreground">
                            <tr className="border-b">
                                <th className="h-9 px-3 font-medium">Sender</th>
                                <th className="h-9 px-3 font-medium">From addresses</th>
                                <th className="h-9 px-3 font-medium">Domain health</th>
                                <th className="h-9 px-3 text-right font-medium">Sent 24 h</th>
                                <th className="h-9 px-3 text-right font-medium">Limit</th>
                                <th className="h-9 px-3 font-medium">Last used</th>
                            </tr>
                        </thead>
                        <tbody className="text-[13px]">
                            {senders.map((s) => (
                                <tr
                                    key={s.id}
                                    className={cn(
                                        'border-b align-top last:border-b-0',
                                        s.revokedAt && 'text-muted-foreground',
                                    )}
                                >
                                    <td className="px-3 py-3">
                                        <Link
                                            href={`/sending/${s.id}`}
                                            className="font-medium text-foreground hover:underline"
                                        >
                                            {s.name}
                                        </Link>
                                        <div className="text-muted-foreground">{s.domain}</div>
                                        {s.revokedAt && <div className="mt-1">Revoked {ago(s.revokedAt)}</div>}
                                        {s.server.state === 'applying' && (
                                            <div className="mt-1 text-muted-foreground">
                                                Applying on the mail server…
                                            </div>
                                        )}
                                        {s.server.state === 'failed' && (
                                            <div className="mt-1 text-danger">
                                                The mail server didn't apply the last change.
                                            </div>
                                        )}
                                    </td>
                                    <td className="px-3 py-3">
                                        {s.froms.map((from) => (
                                            <div key={from} className="font-mono">
                                                {from}
                                            </div>
                                        ))}
                                    </td>
                                    <td className="px-3 py-3">{s.revokedAt ? '' : <HealthMark health={s.health} />}</td>
                                    <td className="px-3 py-3 text-right tabular-nums">{s.sent24h.toLocaleString()}</td>
                                    <td className="px-3 py-3 text-right whitespace-nowrap tabular-nums">
                                        {s.limitHour.toLocaleString()} an hour
                                    </td>
                                    <td className="px-3 py-3 whitespace-nowrap">
                                        {s.lastUsedAt ? ago(s.lastUsedAt) : 'Never'}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}

            <NewSender open={creating} onOpenChange={setCreating} domains={domains} presets={limitPresets} />
        </AppLayout>
    );
}

function NewSender({
    open,
    onOpenChange,
    domains,
    presets,
}: {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    domains: string[];
    presets: number[];
}) {
    const form = useForm({ domain: domains[0] ?? '', name: '', froms: [] as string[], limit_hour: 200 });
    const [another, setAnother] = useState('');
    const [custom, setCustom] = useState(false);

    useEffect(() => {
        if (open) {
            form.reset();
            form.clearErrors();
            setAnother('');
            setCustom(false);
        }
        // Only when the panel opens.
    }, [open]);

    function submit(event: React.FormEvent) {
        event.preventDefault();
        const typed = fullAddress(another, form.data.domain);
        form.transform((data) => ({
            ...data,
            froms: typed && !data.froms.includes(typed) ? [...data.froms, typed] : data.froms,
        }));
        form.post('/sending');
    }

    return (
        <Sheet open={open} onOpenChange={onOpenChange}>
            <SheetContent aria-describedby="new-sender-help">
                <form onSubmit={submit} className="flex h-full flex-col">
                    <div className="flex flex-col gap-1 border-b px-6 py-5">
                        <SheetTitle className="text-[17px] font-semibold">New sender</SheetTitle>
                        <SheetDescription id="new-sender-help" className="text-[13px] text-muted-foreground">
                            For one app or website. You get its SMTP login and API key on the next screen.
                        </SheetDescription>
                    </div>
                    <div className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-5">
                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="sender-domain">Domain</Label>
                            <select
                                id="sender-domain"
                                value={form.data.domain}
                                onChange={(event) =>
                                    form.setData({ ...form.data, domain: event.target.value, froms: [] })
                                }
                                className="h-9 rounded-md border border-input bg-card px-2 font-mono text-[13px]"
                            >
                                {domains.map((d) => (
                                    <option key={d} value={d}>
                                        {d}
                                    </option>
                                ))}
                            </select>
                            <FieldError message={form.errors.domain} />
                        </div>

                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="sender-name">Name</Label>
                            <Input
                                id="sender-name"
                                value={form.data.name}
                                onChange={(event) => form.setData('name', event.target.value)}
                                placeholder="Website contact form"
                                maxLength={80}
                                required
                                autoFocus
                            />
                            <p className="text-xs text-muted-foreground">
                                Shown in Logs, so you can tell which app sent what.
                            </p>
                            <FieldError message={form.errors.name} />
                        </div>

                        <FromAddresses
                            domain={form.data.domain}
                            value={form.data.froms}
                            onChange={(froms) => form.setData('froms', froms)}
                            pending={another}
                            onPendingChange={setAnother}
                            error={form.errors.froms}
                        />

                        <fieldset className="flex flex-col gap-1.5">
                            <legend className="mb-1.5 text-[13px] font-medium">Rate limit</legend>
                            <div className="flex flex-wrap gap-1.5">
                                {presets.map((p) => (
                                    <button
                                        key={p}
                                        type="button"
                                        aria-pressed={!custom && form.data.limit_hour === p}
                                        onClick={() => {
                                            setCustom(false);
                                            form.setData('limit_hour', p);
                                        }}
                                        className={cn(
                                            'h-8 rounded-md border px-3 text-[13px] tabular-nums',
                                            !custom && form.data.limit_hour === p
                                                ? 'border-foreground font-medium'
                                                : 'text-muted-foreground',
                                        )}
                                    >
                                        {p.toLocaleString()}/h
                                    </button>
                                ))}
                                <button
                                    type="button"
                                    aria-pressed={custom}
                                    onClick={() => setCustom(true)}
                                    className={cn(
                                        'h-8 rounded-md border px-3 text-[13px]',
                                        custom ? 'border-foreground font-medium' : 'text-muted-foreground',
                                    )}
                                >
                                    Custom
                                </button>
                            </div>
                            {custom && (
                                <Input
                                    type="number"
                                    aria-label="Messages per hour"
                                    min={1}
                                    max={10000}
                                    value={form.data.limit_hour}
                                    onChange={(event) => form.setData('limit_hour', Number(event.target.value))}
                                    className="w-32 tabular-nums"
                                />
                            )}
                            <p className="text-xs text-muted-foreground">
                                A website form rarely needs more than 200 an hour. A low limit stops a hacked form from
                                getting the server blocklisted.
                            </p>
                            <FieldError message={form.errors.limit_hour} />
                        </fieldset>
                    </div>
                    <div className="flex justify-end gap-2 border-t px-6 py-4">
                        <SheetClose asChild>
                            <Button type="button" variant="outline">
                                Cancel
                            </Button>
                        </SheetClose>
                        <Button type="submit" disabled={form.processing}>
                            Create sender
                        </Button>
                    </div>
                </form>
            </SheetContent>
        </Sheet>
    );
}
