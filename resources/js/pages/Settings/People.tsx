import { router, useForm } from '@inertiajs/react';
import { MoreHorizontal, UserPlus } from 'lucide-react';
import { useEffect, useState } from 'react';

import { CopyButton } from '@/components/copy-button';
import { FieldError } from '@/components/field-error';
import { SettingsTabs } from '@/components/settings-tabs';
import { StatusMark } from '@/components/status-pill';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
    Dialog,
    DialogClose,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AppLayout, { PageHeader } from '@/layouts/AppLayout';
import { explain, postJson } from '@/lib/http';
import { ago } from '@/lib/time';
import type { Role } from '@/types';

interface Person {
    id: number;
    name: string;
    email: string;
    role: Role;
    domains: string[];
    twoFactor: boolean;
    access: 'active' | 'invited' | 'invitation_expired';
    lastActiveAt: string | null;
    you: boolean;
}

interface Props {
    people: Person[];
    domains: string[];
    canEmail: boolean;
}

type Action = { kind: 'domains' | 'remove' | 'link' | 'resetLink' | 'reset'; person: Person };

export default function People({ people, domains, canEmail }: Props) {
    const [inviting, setInviting] = useState(false);
    const [action, setAction] = useState<Action | null>(null);

    return (
        <AppLayout title="Settings">
            <PageHeader title="Settings" />
            <SettingsTabs />

            <div className="mb-4 flex flex-wrap items-end justify-between gap-4">
                <p className="max-w-[620px] text-[13px] text-muted-foreground">
                    People who can sign in to this dashboard. Their dashboard login is separate from their mailbox, so a
                    leaked mailbox password can't change server settings.
                </p>
                <Button onClick={() => setInviting(true)}>
                    <UserPlus aria-hidden />
                    Invite person
                </Button>
            </div>

            <div className="overflow-x-auto rounded-lg border bg-card">
                <table className="w-full border-collapse text-left">
                    <thead className="text-xs text-muted-foreground">
                        <tr className="border-b">
                            <th className="h-9 px-3 font-medium">Person</th>
                            <th className="h-9 px-3 font-medium">Role</th>
                            <th className="h-9 px-3 font-medium">Can manage</th>
                            <th className="h-9 px-3 font-medium">Two-step sign-in</th>
                            <th className="h-9 px-3 font-medium">Last active</th>
                            <th className="h-9 w-12 px-3">
                                <span className="sr-only">Actions</span>
                            </th>
                        </tr>
                    </thead>
                    <tbody>
                        {people.map((p) => (
                            <tr key={p.id} className="border-b last:border-b-0">
                                <td className="h-[52px] px-3">
                                    <div className="flex flex-col">
                                        <span className="text-[13.5px] font-medium">
                                            {p.name}
                                            {p.you && <span className="font-normal text-muted-foreground"> (you)</span>}
                                        </span>
                                        <span className="font-mono text-xs text-muted-foreground">{p.email}</span>
                                    </div>
                                </td>
                                <td className="px-3">
                                    <RoleSelect person={p} />
                                </td>
                                <td className="px-3 text-[13px]">
                                    {p.role === 'admin' ? (
                                        'All domains'
                                    ) : p.domains.length === 0 ? (
                                        <StatusMark tone="warn">No domains yet</StatusMark>
                                    ) : (
                                        <span className="flex flex-wrap gap-1">
                                            {p.domains.map((d) => (
                                                <span
                                                    key={d}
                                                    className="rounded-sm border bg-muted px-1.5 py-0.5 font-mono text-xs"
                                                >
                                                    {d}
                                                </span>
                                            ))}
                                        </span>
                                    )}
                                </td>
                                <td className="px-3">
                                    {p.access !== 'active' ? (
                                        <span className="text-[13px] text-muted-foreground">Not set up yet</span>
                                    ) : p.twoFactor ? (
                                        <StatusMark tone="ok">On</StatusMark>
                                    ) : (
                                        <StatusMark tone="warn">Off</StatusMark>
                                    )}
                                </td>
                                <td className="px-3 text-[13px] text-muted-foreground">
                                    {p.access !== 'active'
                                        ? p.access === 'invitation_expired'
                                            ? 'Invitation expired'
                                            : 'Invited, not signed in'
                                        : p.lastActiveAt
                                          ? ago(p.lastActiveAt)
                                          : 'Never'}
                                </td>
                                <td className="px-3">
                                    {!p.you && (
                                        <PersonMenu
                                            person={p}
                                            canEmail={canEmail}
                                            onAction={(kind) => setAction({ kind, person: p })}
                                        />
                                    )}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>

            <dl className="mt-6 grid max-w-[880px] gap-4 text-[13px] sm:grid-cols-2">
                <div className="flex flex-col gap-1">
                    <dt className="font-medium">Admin</dt>
                    <dd className="text-muted-foreground">
                        Everything: all domains, server settings, people and roles, mail exports of any mailbox. Admins
                        must use two-step sign-in.
                    </dd>
                </div>
                <div className="flex flex-col gap-1">
                    <dt className="font-medium">Domain owner</dt>
                    <dd className="text-muted-foreground">
                        Only the domains listed for them: mailboxes, aliases, senders, calendars, DNS health and logs.
                        They never see other domains, server settings or this page. Every request is checked on the
                        server, not just hidden in the menu.
                    </dd>
                </div>
            </dl>

            <InvitePerson open={inviting} onClose={() => setInviting(false)} domains={domains} canEmail={canEmail} />
            <EditDomains
                person={action?.kind === 'domains' ? action.person : null}
                domains={domains}
                onClose={() => setAction(null)}
            />
            <RemovePerson person={action?.kind === 'remove' ? action.person : null} onClose={() => setAction(null)} />
            <LinkDialog
                kind="invite"
                person={action?.kind === 'link' ? action.person : null}
                onClose={() => setAction(null)}
            />
            <LinkDialog
                kind="reset"
                person={action?.kind === 'resetLink' ? action.person : null}
                onClose={() => setAction(null)}
            />
            <ResetTwoFactor person={action?.kind === 'reset' ? action.person : null} onClose={() => setAction(null)} />
        </AppLayout>
    );
}

function RoleSelect({ person }: { person: Person }) {
    return (
        <>
            <label className="sr-only" htmlFor={`role-${person.id}`}>
                Role for {person.name}
            </label>
            <select
                id={`role-${person.id}`}
                value={person.role}
                disabled={person.you}
                title={person.you ? "You can't change your own role." : undefined}
                onChange={(event) =>
                    router.put(
                        `/settings/people/${person.id}/role`,
                        { role: event.target.value },
                        { preserveScroll: true },
                    )
                }
                className="h-[30px] rounded-md border border-input bg-card px-2 text-[13px] disabled:opacity-60"
            >
                <option value="admin">Admin</option>
                <option value="domain_owner">Domain owner</option>
            </select>
        </>
    );
}

function PersonMenu({
    person,
    canEmail,
    onAction,
}: {
    person: Person;
    canEmail: boolean;
    onAction: (kind: Action['kind']) => void;
}) {
    return (
        <DropdownMenu>
            <DropdownMenuTrigger asChild>
                <Button variant="ghost" size="icon-sm" aria-label={`Actions for ${person.name}`}>
                    <MoreHorizontal className="size-4" aria-hidden />
                </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
                {person.role === 'domain_owner' && (
                    <DropdownMenuItem onSelect={() => onAction('domains')}>Change domains…</DropdownMenuItem>
                )}
                {person.access !== 'active' && canEmail && (
                    <DropdownMenuItem
                        onSelect={() =>
                            router.post(`/settings/people/${person.id}/invitation`, {}, { preserveScroll: true })
                        }
                    >
                        Send a new invitation
                    </DropdownMenuItem>
                )}
                {person.access !== 'active' && (
                    <DropdownMenuItem onSelect={() => onAction('link')}>Copy a new invite link…</DropdownMenuItem>
                )}
                {person.access === 'active' && (
                    <DropdownMenuItem onSelect={() => onAction('resetLink')}>
                        Copy a password reset link…
                    </DropdownMenuItem>
                )}
                {person.twoFactor && (
                    <DropdownMenuItem onSelect={() => onAction('reset')}>Reset two-step sign-in…</DropdownMenuItem>
                )}
                <DropdownMenuSeparator />
                <DropdownMenuItem variant="destructive" onSelect={() => onAction('remove')}>
                    Remove…
                </DropdownMenuItem>
            </DropdownMenuContent>
        </DropdownMenu>
    );
}

function DomainChecklist({
    domains,
    picked,
    onChange,
}: {
    domains: string[];
    picked: string[];
    onChange: (picked: string[]) => void;
}) {
    if (domains.length === 0) {
        return <p className="text-[13px] text-muted-foreground">There are no domains yet. Add one first.</p>;
    }
    return (
        <ul className="max-h-[200px] overflow-y-auto rounded-lg border">
            {domains.map((d) => (
                <li key={d} className="border-b last:border-b-0">
                    <label className="flex cursor-pointer items-center gap-2.5 px-3 py-2 font-mono text-[13px]">
                        <Checkbox
                            checked={picked.includes(d)}
                            onCheckedChange={(on) =>
                                onChange(on === true ? [...picked, d] : picked.filter((x) => x !== d))
                            }
                        />
                        {d}
                    </label>
                </li>
            ))}
        </ul>
    );
}

function InvitePerson({
    open,
    onClose,
    domains,
    canEmail,
}: {
    open: boolean;
    onClose: () => void;
    domains: string[];
    canEmail: boolean;
}) {
    const form = useForm({ name: '', email: '', role: 'domain_owner' as Role, domains: [] as string[] });

    useEffect(() => {
        if (open) {
            form.reset();
            form.clearErrors();
        }
        // Only when the dialog opens.
    }, [open]);

    return (
        <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
            <DialogContent className="sm:max-w-[520px]">
                <form
                    className="flex flex-col gap-4"
                    onSubmit={(event) => {
                        event.preventDefault();
                        form.post('/settings/people', { preserveScroll: true, onSuccess: onClose });
                    }}
                >
                    <DialogHeader>
                        <DialogTitle>Invite person</DialogTitle>
                        <DialogDescription>
                            {canEmail
                                ? 'They get an email with a link to choose their password. The link works once, for 7 days.'
                                : "Email isn't set up here, so you'll copy their invite link from the row's menu and send it yourself."}
                        </DialogDescription>
                    </DialogHeader>
                    <div className="flex flex-col gap-1.5">
                        <Label htmlFor="invite-name">Name</Label>
                        <Input
                            id="invite-name"
                            value={form.data.name}
                            onChange={(event) => form.setData('name', event.target.value)}
                            required
                            autoFocus
                        />
                        <FieldError message={form.errors.name} />
                    </div>
                    <div className="flex flex-col gap-1.5">
                        <Label htmlFor="invite-email">Email</Label>
                        <Input
                            id="invite-email"
                            type="email"
                            value={form.data.email}
                            onChange={(event) => form.setData('email', event.target.value)}
                            required
                            className="font-mono"
                        />
                        <FieldError message={form.errors.email} />
                    </div>
                    <fieldset className="flex flex-col gap-2">
                        <legend className="mb-1.5 text-[13px] font-medium">Role</legend>
                        {(
                            [
                                ['domain_owner', 'Domain owner', 'Manages only the domains you pick below.'],
                                ['admin', 'Admin', 'Everything, including this page. Must use two-step sign-in.'],
                            ] as const
                        ).map(([id, label, help]) => (
                            <label key={id} className="flex cursor-pointer items-start gap-2.5 text-[13px]">
                                <input
                                    type="radio"
                                    name="role"
                                    checked={form.data.role === id}
                                    onChange={() => form.setData('role', id)}
                                    className="mt-1 accent-foreground"
                                />
                                <span className="flex flex-col">
                                    <span className="font-medium">{label}</span>
                                    <span className="text-xs text-muted-foreground">{help}</span>
                                </span>
                            </label>
                        ))}
                    </fieldset>
                    {form.data.role === 'domain_owner' && (
                        <div className="flex flex-col gap-1.5">
                            <span className="text-[13px] font-medium">Domains they manage</span>
                            <DomainChecklist
                                domains={domains}
                                picked={form.data.domains}
                                onChange={(picked) => form.setData('domains', picked)}
                            />
                            <FieldError message={form.errors.domains} />
                        </div>
                    )}
                    <DialogFooter>
                        <DialogClose asChild>
                            <Button type="button" variant="outline">
                                Cancel
                            </Button>
                        </DialogClose>
                        <Button type="submit" disabled={form.processing}>
                            {canEmail ? 'Send invitation' : 'Add person'}
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}

function EditDomains({ person, domains, onClose }: { person: Person | null; domains: string[]; onClose: () => void }) {
    const form = useForm({ domains: [] as string[] });

    useEffect(() => {
        if (person) {
            form.clearErrors();
            form.setData('domains', person.domains);
        }
        // Only when the dialog opens.
    }, [person]);

    return (
        <Dialog open={person !== null} onOpenChange={(open) => !open && onClose()}>
            {person && (
                <DialogContent>
                    <form
                        className="flex flex-col gap-4"
                        onSubmit={(event) => {
                            event.preventDefault();
                            form.put(`/settings/people/${person.id}/domains`, {
                                preserveScroll: true,
                                onSuccess: onClose,
                            });
                        }}
                    >
                        <DialogHeader>
                            <DialogTitle>Domains for {person.name}</DialogTitle>
                            <DialogDescription>
                                They see and manage only these. Removing a domain takes effect on their next click.
                            </DialogDescription>
                        </DialogHeader>
                        <DomainChecklist
                            domains={domains}
                            picked={form.data.domains}
                            onChange={(picked) => form.setData('domains', picked)}
                        />
                        <FieldError message={form.errors.domains} />
                        <DialogFooter>
                            <DialogClose asChild>
                                <Button type="button" variant="outline">
                                    Cancel
                                </Button>
                            </DialogClose>
                            <Button type="submit" disabled={form.processing}>
                                Save domains
                            </Button>
                        </DialogFooter>
                    </form>
                </DialogContent>
            )}
        </Dialog>
    );
}

function ResetTwoFactor({ person, onClose }: { person: Person | null; onClose: () => void }) {
    const [busy, setBusy] = useState(false);

    return (
        <Dialog open={person !== null} onOpenChange={(open) => !open && onClose()}>
            {person && (
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>Reset two-step sign-in for {person.name}?</DialogTitle>
                        <DialogDescription>
                            For when they've lost their phone. Their next sign-in asks only for the password,
                            {person.role === 'admin'
                                ? ' and then makes them set up two-step sign-in again on the new phone.'
                                : ' until they turn two-step sign-in on again.'}{' '}
                            Check it's really them asking before you do this.
                        </DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <DialogClose asChild>
                            <Button variant="outline">Cancel</Button>
                        </DialogClose>
                        <Button
                            disabled={busy}
                            onClick={() =>
                                router.post(
                                    `/settings/people/${person.id}/two-factor-reset`,
                                    {},
                                    {
                                        preserveScroll: true,
                                        onStart: () => setBusy(true),
                                        onFinish: () => setBusy(false),
                                        onSuccess: onClose,
                                    },
                                )
                            }
                        >
                            Reset two-step sign-in
                        </Button>
                    </DialogFooter>
                </DialogContent>
            )}
        </Dialog>
    );
}

function RemovePerson({ person, onClose }: { person: Person | null; onClose: () => void }) {
    const [busy, setBusy] = useState(false);

    return (
        <Dialog open={person !== null} onOpenChange={(open) => !open && onClose()}>
            {person && (
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>Remove {person.name}?</DialogTitle>
                        <DialogDescription>
                            {person.email} can no longer sign in to the dashboard, and is signed out now. Mailboxes and
                            everything they set up stay as they are, and the audit log keeps what they did.
                        </DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <DialogClose asChild>
                            <Button variant="outline">Cancel</Button>
                        </DialogClose>
                        <Button
                            variant="destructive"
                            disabled={busy}
                            onClick={() =>
                                router.delete(`/settings/people/${person.id}`, {
                                    preserveScroll: true,
                                    onStart: () => setBusy(true),
                                    onFinish: () => setBusy(false),
                                    onSuccess: onClose,
                                })
                            }
                        >
                            Remove
                        </Button>
                    </DialogFooter>
                </DialogContent>
            )}
        </Dialog>
    );
}

const LINKS = {
    invite: {
        title: 'Invite link for',
        url: 'invitation-link',
        explain: (email: string) =>
            `A new link works once, for 7 days. Any link sent to them before stops working. Send it only to ${email}: whoever opens it chooses the password.`,
    },
    reset: {
        title: 'Password reset link for',
        url: 'password-reset-link',
        explain: (email: string) =>
            `For when they've forgotten their password. The link works once, for 60 minutes, and any earlier link stops working. Send it only to ${email}: whoever opens it chooses the password. Two-step sign-in still applies.`,
    },
};

function LinkDialog({
    kind,
    person,
    onClose,
}: {
    kind: keyof typeof LINKS;
    person: Person | null;
    onClose: () => void;
}) {
    const copy = LINKS[kind];
    const [link, setLink] = useState<string | null>(null);
    const [failed, setFailed] = useState<string | null>(null);

    useEffect(() => {
        setLink(null);
        setFailed(null);
    }, [person]);

    return (
        <Dialog open={person !== null} onOpenChange={(open) => !open && onClose()}>
            {person && (
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>
                            {copy.title} {person.name}
                        </DialogTitle>
                        <DialogDescription>{copy.explain(person.email)}</DialogDescription>
                    </DialogHeader>
                    {link ? (
                        <div className="flex items-center gap-2">
                            <span className="flex-1 rounded-md border bg-muted px-2.5 py-1.5 font-mono text-xs break-all">
                                {link}
                            </span>
                            <CopyButton text={link} label="Copy" />
                        </div>
                    ) : (
                        failed && <FieldError message={failed} />
                    )}
                    <DialogFooter>
                        <DialogClose asChild>
                            <Button variant="outline">{link ? 'Done' : 'Cancel'}</Button>
                        </DialogClose>
                        {!link && (
                            <Button
                                onClick={() =>
                                    postJson<{ link: string }>(`/settings/people/${person.id}/${copy.url}`)
                                        .then((answer) => setLink(answer.link))
                                        .catch((error: unknown) =>
                                            setFailed(explain(error, "The link couldn't be made. Try again.")),
                                        )
                                }
                            >
                                Make a new link
                            </Button>
                        )}
                    </DialogFooter>
                </DialogContent>
            )}
        </Dialog>
    );
}
