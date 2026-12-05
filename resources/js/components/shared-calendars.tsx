import { router, useForm } from '@inertiajs/react';
import { Plus, X } from 'lucide-react';
import { useState } from 'react';

import { FieldError } from '@/components/field-error';
import { StatusMark } from '@/components/status-pill';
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
import { Sheet, SheetClose, SheetContent, SheetDescription, SheetTitle } from '@/components/ui/sheet';
import { cn } from '@/lib/utils';

export type Permission = 'view' | 'edit';

export type SharingState = { state: 'ready' } | { state: 'applying' } | { state: 'failed'; message: string | null };

export interface SharedCalendarRow {
    id: number;
    name: string;
    owner: string;
    path: string;
    events: number | null;
    shares: { id: number; address: string; permission: Permission }[];
}

export const CAN: Record<Permission, string> = { edit: 'Can edit', view: 'Can view' };

const selectClass = 'h-9 rounded-md border border-input bg-card px-2 text-[13px]';

export function SharedCalendars({
    calendars,
    mailboxes,
    sharing,
}: {
    calendars: SharedCalendarRow[];
    mailboxes: string[];
    sharing: SharingState;
}) {
    const [creating, setCreating] = useState(false);
    const [stopping, setStopping] = useState<SharedCalendarRow | null>(null);

    return (
        <section className="flex max-w-[1040px] flex-col gap-3" aria-labelledby="shared-title">
            <div className="flex flex-wrap items-end justify-between gap-3">
                <h2 id="shared-title" className="text-base font-semibold">
                    Shared calendars
                </h2>
                <Button onClick={() => setCreating(true)} disabled={mailboxes.length < 1}>
                    <Plus aria-hidden />
                    New shared calendar
                </Button>
            </div>

            {calendars.length === 0 ? (
                <p className="max-w-[640px] text-[13px] text-muted-foreground">
                    None yet. A shared calendar belongs to one mailbox and shows up in the apps of everyone you share it
                    with, such as a team's leave or a clinic's bookings.
                </p>
            ) : (
                <div className="overflow-x-auto rounded-lg border bg-card">
                    <table className="w-full text-[13.5px]">
                        <thead>
                            <tr className="border-b text-left text-xs text-muted-foreground">
                                <th className="h-9 px-3 font-medium">Calendar</th>
                                <th className="h-9 px-3 font-medium">Owner</th>
                                <th className="h-9 px-3 font-medium">Shared with</th>
                                <th className="h-9 px-3 text-right font-medium">Events</th>
                                <th className="h-9 px-3">
                                    <span className="sr-only">Actions</span>
                                </th>
                            </tr>
                        </thead>
                        <tbody>
                            {calendars.map((calendar) => (
                                <tr key={calendar.id} className="border-b align-top last:border-b-0">
                                    <td className="px-3 py-2.5">
                                        <div className="font-medium">{calendar.name}</div>
                                        <div className="font-mono text-xs text-muted-foreground">{calendar.path}</div>
                                    </td>
                                    <td className="px-3 py-2.5 font-mono text-[12.5px]">{calendar.owner}</td>
                                    <td className="px-3 py-2">
                                        <People calendar={calendar} mailboxes={mailboxes} />
                                    </td>
                                    <td className="px-3 py-2.5 text-right tabular-nums">
                                        {calendar.events?.toLocaleString() ?? '–'}
                                    </td>
                                    <td className="px-3 py-2 text-right">
                                        <Button variant="ghost" size="sm" onClick={() => setStopping(calendar)}>
                                            Stop sharing
                                        </Button>
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}

            {sharing.state === 'applying' && (
                <p className="text-[13px] text-muted-foreground" role="status">
                    Writing the change to Radicale…
                </p>
            )}
            {sharing.state === 'failed' && (
                <div className="flex flex-col gap-0.5 text-[13px]" role="alert">
                    <StatusMark tone="bad">The last sharing change didn't reach Radicale</StatusMark>
                    <span className="text-muted-foreground">
                        {sharing.message ?? 'No reason was given.'} The next change tries again with everything.
                    </span>
                </div>
            )}
            {calendars.length > 0 && (
                <p className="max-w-[720px] text-xs text-muted-foreground">
                    A shared calendar shows up by itself in each person's app on its next sync, beside their own.
                    Removing someone takes it off their devices; stopping sharing leaves the calendar and its events
                    with the owner.
                </p>
            )}

            <NewSharedCalendar open={creating} onOpenChange={setCreating} mailboxes={mailboxes} />
            <StopSharing calendar={stopping} onClose={() => setStopping(null)} />
        </section>
    );
}

function People({ calendar, mailboxes }: { calendar: SharedCalendarRow; mailboxes: string[] }) {
    const [adding, setAdding] = useState(false);
    const base = `/calendars/shared/${calendar.id}/shares`;
    const available = mailboxes.filter((m) => m !== calendar.owner && !calendar.shares.some((s) => s.address === m));

    return (
        <div className="flex flex-col gap-1.5">
            <ul className="flex flex-wrap gap-1.5">
                {calendar.shares.map((share) => (
                    <li
                        key={share.id}
                        className="inline-flex h-7 items-center gap-1 rounded-md border bg-muted/60 pr-0.5 pl-2"
                    >
                        <span className="font-mono text-[12.5px]">{share.address}</span>
                        <select
                            aria-label={`Permission for ${share.address}`}
                            value={share.permission}
                            onChange={(event) =>
                                router.put(
                                    `${base}/${share.id}`,
                                    { permission: event.target.value },
                                    { preserveScroll: true },
                                )
                            }
                            className="h-6 rounded bg-transparent px-1 text-xs text-muted-foreground"
                        >
                            <option value="edit">{CAN.edit}</option>
                            <option value="view">{CAN.view}</option>
                        </select>
                        <button
                            type="button"
                            aria-label={`Remove ${share.address}`}
                            onClick={() => router.delete(`${base}/${share.id}`, { preserveScroll: true })}
                            className="grid size-6 place-items-center rounded text-muted-foreground hover:bg-background hover:text-foreground"
                        >
                            <X className="size-3.5" aria-hidden />
                        </button>
                    </li>
                ))}
            </ul>
            {adding ? (
                <AddPerson calendar={calendar} available={available} onDone={() => setAdding(false)} />
            ) : (
                available.length > 0 && (
                    <Button variant="outline" size="sm" className="self-start" onClick={() => setAdding(true)}>
                        Add person
                    </Button>
                )
            )}
        </div>
    );
}

function AddPerson({
    calendar,
    available,
    onDone,
}: {
    calendar: SharedCalendarRow;
    available: string[];
    onDone: () => void;
}) {
    const form = useForm({ mailbox: available[0] ?? '', permission: 'edit' as Permission });

    return (
        <form
            onSubmit={(event) => {
                event.preventDefault();
                form.post(`/calendars/shared/${calendar.id}/shares`, { preserveScroll: true, onSuccess: onDone });
            }}
            className="flex flex-col gap-1"
        >
            <div className="flex flex-wrap items-center gap-1.5">
                <select
                    aria-label={`Mailbox to share ${calendar.name} with`}
                    value={form.data.mailbox}
                    onChange={(event) => form.setData('mailbox', event.target.value)}
                    className={cn(selectClass, 'h-8 font-mono text-[12.5px]')}
                    autoFocus
                >
                    {available.map((m) => (
                        <option key={m} value={m}>
                            {m}
                        </option>
                    ))}
                </select>
                <select
                    aria-label="Permission"
                    value={form.data.permission}
                    onChange={(event) => form.setData('permission', event.target.value as Permission)}
                    className={cn(selectClass, 'h-8')}
                >
                    <option value="edit">{CAN.edit}</option>
                    <option value="view">{CAN.view}</option>
                </select>
                <Button type="submit" size="sm" disabled={form.processing}>
                    Add
                </Button>
                <Button type="button" variant="ghost" size="sm" onClick={onDone}>
                    Cancel
                </Button>
            </div>
            <FieldError message={form.errors.mailbox} />
        </form>
    );
}

function NewSharedCalendar({
    open,
    onOpenChange,
    mailboxes,
}: {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    mailboxes: string[];
}) {
    const form = useForm({
        name: '',
        owner: mailboxes[0] ?? '',
        people: [] as string[],
        permission: 'edit' as Permission,
    });
    const candidates = mailboxes.filter((m) => m !== form.data.owner && !form.data.people.includes(m));
    const [pick, setPick] = useState('');
    const picked = candidates.includes(pick) ? pick : (candidates[0] ?? '');

    function submit(event: React.FormEvent) {
        event.preventDefault();
        form.post('/calendars/shared', {
            preserveScroll: true,
            onSuccess: () => {
                form.reset();
                onOpenChange(false);
            },
        });
    }

    return (
        <Sheet open={open} onOpenChange={onOpenChange}>
            <SheetContent aria-describedby="new-calendar-help">
                <form onSubmit={submit} className="flex h-full flex-col">
                    <div className="flex flex-col gap-1 border-b px-6 py-5">
                        <SheetTitle className="text-[17px] font-semibold">New shared calendar</SheetTitle>
                        <SheetDescription id="new-calendar-help" className="text-[13px] text-muted-foreground">
                            Made in the owner's calendars, then shared. You can add or remove people later.
                        </SheetDescription>
                    </div>
                    <div className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-5">
                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="calendar-name">Name</Label>
                            <Input
                                id="calendar-name"
                                value={form.data.name}
                                onChange={(event) => form.setData('name', event.target.value)}
                                placeholder="Team"
                                maxLength={60}
                                required
                                autoFocus
                            />
                            <p className="text-xs text-muted-foreground">What it's called in everyone's app.</p>
                            <FieldError message={form.errors.name} />
                        </div>

                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="calendar-owner">Owner</Label>
                            <select
                                id="calendar-owner"
                                value={form.data.owner}
                                onChange={(event) =>
                                    form.setData({
                                        ...form.data,
                                        owner: event.target.value,
                                        people: form.data.people.filter((p) => p !== event.target.value),
                                    })
                                }
                                className={cn(selectClass, 'font-mono')}
                            >
                                {mailboxes.map((m) => (
                                    <option key={m} value={m}>
                                        {m}
                                    </option>
                                ))}
                            </select>
                            <p className="text-xs text-muted-foreground">
                                The calendar lives with this mailbox and stays with it if sharing stops.
                            </p>
                            <FieldError message={form.errors.owner} />
                        </div>

                        <fieldset className="flex flex-col gap-1.5">
                            <legend className="mb-1.5 text-[13px] font-medium">Share with</legend>
                            {form.data.people.length > 0 && (
                                <ul className="flex flex-col gap-1">
                                    {form.data.people.map((person) => (
                                        <li key={person} className="flex items-center justify-between gap-2">
                                            <span className="font-mono text-[13px]">{person}</span>
                                            <button
                                                type="button"
                                                aria-label={`Remove ${person}`}
                                                onClick={() =>
                                                    form.setData(
                                                        'people',
                                                        form.data.people.filter((p) => p !== person),
                                                    )
                                                }
                                                className="grid size-7 place-items-center rounded text-muted-foreground hover:bg-muted hover:text-foreground"
                                            >
                                                <X className="size-3.5" aria-hidden />
                                            </button>
                                        </li>
                                    ))}
                                </ul>
                            )}
                            {candidates.length > 0 && (
                                <div className="flex gap-1.5">
                                    <select
                                        aria-label="Mailbox to share with"
                                        value={picked}
                                        onChange={(event) => setPick(event.target.value)}
                                        className={cn(selectClass, 'min-w-0 flex-1 font-mono')}
                                    >
                                        {candidates.map((m) => (
                                            <option key={m} value={m}>
                                                {m}
                                            </option>
                                        ))}
                                    </select>
                                    <Button
                                        type="button"
                                        variant="outline"
                                        onClick={() => form.setData('people', [...form.data.people, picked])}
                                    >
                                        Add
                                    </Button>
                                </div>
                            )}
                            <FieldError message={form.errors.people} />
                        </fieldset>

                        <fieldset className="flex flex-col gap-1.5">
                            <legend className="mb-1.5 text-[13px] font-medium">They</legend>
                            <div className="flex gap-1.5">
                                {(['edit', 'view'] as const).map((permission) => (
                                    <button
                                        key={permission}
                                        type="button"
                                        aria-pressed={form.data.permission === permission}
                                        onClick={() => form.setData('permission', permission)}
                                        className={cn(
                                            'h-8 rounded-md border px-3 text-[13px]',
                                            form.data.permission === permission
                                                ? 'border-foreground font-medium'
                                                : 'text-muted-foreground',
                                        )}
                                    >
                                        {permission === 'edit' ? 'Can add and change events' : 'Can only view'}
                                    </button>
                                ))}
                            </div>
                        </fieldset>
                    </div>
                    <div className="flex justify-end gap-2 border-t px-6 py-4">
                        <SheetClose asChild>
                            <Button type="button" variant="outline">
                                Cancel
                            </Button>
                        </SheetClose>
                        <Button type="submit" disabled={form.processing}>
                            Create calendar
                        </Button>
                    </div>
                </form>
            </SheetContent>
        </Sheet>
    );
}

function whoLosesIt({ shares }: SharedCalendarRow): string {
    if (shares.length === 0) {
        return 'Nobody has it yet.';
    }
    if (shares.length === 1) {
        return `It disappears from ${shares[0].address}'s apps on their next sync.`;
    }
    return `It disappears from the apps of ${shares.length} people on their next sync.`;
}

function StopSharing({ calendar, onClose }: { calendar: SharedCalendarRow | null; onClose: () => void }) {
    const [busy, setBusy] = useState(false);

    return (
        <Dialog open={calendar !== null} onOpenChange={(next) => !next && onClose()}>
            <DialogContent>
                {calendar && (
                    <>
                        <DialogHeader>
                            <DialogTitle>Stop sharing {calendar.name}?</DialogTitle>
                            <DialogDescription>
                                {whoLosesIt(calendar)} The calendar and its events stay in {calendar.owner}'s calendars;
                                delete it there if it's no longer needed.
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
                                    router.delete(`/calendars/shared/${calendar.id}`, {
                                        preserveScroll: true,
                                        onSuccess: onClose,
                                        onFinish: () => setBusy(false),
                                    });
                                }}
                            >
                                Stop sharing
                            </Button>
                        </DialogFooter>
                    </>
                )}
            </DialogContent>
        </Dialog>
    );
}
