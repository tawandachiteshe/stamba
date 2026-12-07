import { Link, router, useForm, usePage, usePoll } from '@inertiajs/react';
import { MoreHorizontal, Plus, Search } from 'lucide-react';
import { useEffect, useState } from 'react';

import { type ExportRow, ExportMail, latestExport } from '@/components/export-mail';
import { FieldError } from '@/components/field-error';
import { PasswordField, QuotaPicker, suggestPassword } from '@/components/password-field';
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
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Sheet, SheetClose, SheetContent, SheetDescription, SheetTitle } from '@/components/ui/sheet';
import { EmptyState, NoMatchRow } from '@/components/empty-state';
import AppLayout, { PageHeader } from '@/layouts/AppLayout';
import { ago } from '@/lib/time';
import { cn } from '@/lib/utils';

type ServerState = { state: 'ready' } | { state: 'applying' } | { state: 'failed'; message: string | null };

interface MailboxRow {
    address: string;
    displayName: string | null;
    domain: string;
    quotaGb: number;
    status: 'active' | 'suspended';
    suspendedReason: string | null;
    roomGb: number;
    server: ServerState;
    lastLoginAt: string | null;
    lastClient: string | null;
    createdAt: string;
}

interface DomainOption {
    name: string;
    quotaGb: number;
    allocatedGb: number;
}

interface Props {
    mailboxes: MailboxRow[];
    domains: DomainOption[];
    quotaPresets: number[];
    davHost: string | null;
    exports: ExportRow[];
}

type Filter = 'all' | 'suspended' | 'never';

const FILTERS: { id: Filter; label: string; test: (m: MailboxRow) => boolean }[] = [
    { id: 'all', label: 'All', test: () => true },
    { id: 'suspended', label: 'Suspended', test: (m) => m.status === 'suspended' },
    { id: 'never', label: 'Never signed in', test: (m) => m.lastLoginAt === null },
];

export default function MailboxesIndex({ mailboxes, domains, quotaPresets, davHost, exports }: Props) {
    // Ctrl K links here with `?q=` to show one mailbox, or `?new=` to add one on a domain.
    const [linked] = useState(() => new URLSearchParams(window.location.search));
    const [domain, setDomain] = useState(() => linked.get('new') ?? '');
    const [filter, setFilter] = useState<Filter>('all');
    const [search, setSearch] = useState(() => linked.get('q') ?? '');
    const [creating, setCreating] = useState(() => linked.has('new') && domains.length > 0);
    const [deleting, setDeleting] = useState<MailboxRow | null>(null);
    const [action, setAction] = useState<{ kind: 'password' | 'quota' | 'suspend' | 'enable'; row: MailboxRow } | null>(
        null,
    );
    const [exporting, setExporting] = useState<string | null>(null);
    // While an export builds, check back so its progress bar moves.
    const building = exports.some((e) => e.status === 'queued' || e.status === 'building');
    const poll = usePoll(1_500, { only: ['exports'] }, { autoStart: false });
    useEffect(() => {
        if (building) {
            poll.start();
        } else {
            poll.stop();
        }
    }, [building]);

    const inDomain = domain ? mailboxes.filter((m) => m.domain === domain) : mailboxes;
    const needle = search.trim().toLowerCase();
    const shown = inDomain
        .filter(FILTERS.find((f) => f.id === filter)!.test)
        .filter((m) => !needle || m.address.includes(needle) || (m.displayName ?? '').toLowerCase().includes(needle));
    const allocated = domains.reduce((sum, d) => sum + d.allocatedGb, 0);
    const plans = domains.reduce((sum, d) => sum + d.quotaGb, 0);

    return (
        <AppLayout title="Mailboxes">
            <PageHeader
                title="Mailboxes"
                description={
                    domains.length === 0
                        ? 'Add a domain first; mailboxes live on a domain.'
                        : `${mailboxes.length} ${mailboxes.length === 1 ? 'mailbox' : 'mailboxes'} on ${domains.length} ${domains.length === 1 ? 'domain' : 'domains'}, ${allocated} of ${plans} GB allocated.`
                }
                actions={
                    domains.length > 0 && (
                        <Button onClick={() => setCreating(true)}>
                            <Plus aria-hidden />
                            New mailbox
                        </Button>
                    )
                }
            />

            {mailboxes.length === 0 ? (
                <EmptyState
                    title="No mailboxes yet"
                    action={
                        domains.length > 0 ? (
                            <Button onClick={() => setCreating(true)}>
                                <Plus aria-hidden />
                                New mailbox
                            </Button>
                        ) : (
                            <Button asChild variant="outline">
                                <Link href="/domains">Go to Domains</Link>
                            </Button>
                        )
                    }
                >
                    {domains.length > 0
                        ? 'Each one is a login for mail, calendar and contacts, with its own storage limit.'
                        : 'Mailboxes live on a domain, so add a domain first.'}
                </EmptyState>
            ) : (
                <div className="flex flex-col gap-3">
                    <div className="flex flex-wrap items-center gap-3">
                        <label className="sr-only" htmlFor="domain-filter">
                            Domain
                        </label>
                        <select
                            id="domain-filter"
                            value={domain}
                            onChange={(event) => setDomain(event.target.value)}
                            className="h-[34px] rounded-md border border-input bg-card px-2.5 text-[13px]"
                        >
                            <option value="">All domains</option>
                            {domains.map((d) => (
                                <option key={d.name} value={d.name}>
                                    {d.name}
                                </option>
                            ))}
                        </select>
                        <div role="group" aria-label="Show" className="flex gap-1">
                            {FILTERS.map((f) => (
                                <button
                                    key={f.id}
                                    type="button"
                                    aria-pressed={filter === f.id}
                                    onClick={() => setFilter(f.id)}
                                    className={cn(
                                        'h-[30px] rounded-md px-2.5 text-[13px] text-muted-foreground hover:text-foreground',
                                        filter === f.id && 'bg-muted font-medium text-foreground',
                                    )}
                                >
                                    {f.label} <span className="tabular-nums">{inDomain.filter(f.test).length}</span>
                                </button>
                            ))}
                        </div>
                        <label className="ml-auto flex h-[34px] w-[240px] items-center gap-2 rounded-md border bg-card px-2.5 text-muted-foreground">
                            <Search className="size-3.5" aria-hidden />
                            <span className="sr-only">Search mailboxes</span>
                            <input
                                type="search"
                                value={search}
                                onChange={(event) => setSearch(event.target.value)}
                                placeholder="Search mailboxes"
                                className="w-full bg-transparent text-[13px] text-foreground outline-none"
                            />
                        </label>
                    </div>

                    <div className="overflow-x-auto rounded-lg border bg-card">
                        <table className="w-full border-collapse text-left">
                            <thead className="text-xs text-muted-foreground">
                                <tr className="border-b">
                                    <th className="h-9 px-3 font-medium">Address</th>
                                    <th className="h-9 px-3 font-medium">Storage limit</th>
                                    <th className="h-9 px-3 font-medium">Last sign-in</th>
                                    <th className="h-9 px-3 font-medium">Status</th>
                                    <th className="h-9 w-12 px-3">
                                        <span className="sr-only">Actions</span>
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {shown.map((m) => (
                                    <tr key={m.address} className="border-b last:border-b-0">
                                        <td className="h-[52px] px-3">
                                            <div className="flex flex-col">
                                                <span className="font-mono text-[13.5px] font-medium">{m.address}</span>
                                                {m.displayName && (
                                                    <span className="text-xs text-muted-foreground">
                                                        {m.displayName}
                                                    </span>
                                                )}
                                            </div>
                                        </td>
                                        <td className="px-3 font-mono text-[13px]">{m.quotaGb} GB</td>
                                        <td className="px-3 text-[13px]">
                                            {m.lastLoginAt ? (
                                                <div className="flex flex-col">
                                                    <span>{ago(m.lastLoginAt)}</span>
                                                    {m.lastClient && (
                                                        <span className="text-xs text-muted-foreground">
                                                            {m.lastClient}
                                                        </span>
                                                    )}
                                                </div>
                                            ) : (
                                                <div className="flex flex-col">
                                                    <span>Never</span>
                                                    <span className="text-xs text-muted-foreground">
                                                        Created {ago(m.createdAt)}
                                                    </span>
                                                </div>
                                            )}
                                        </td>
                                        <td className="px-3">
                                            <Status row={m} />
                                        </td>
                                        <td className="px-3">
                                            <DropdownMenu>
                                                <DropdownMenuTrigger asChild>
                                                    <Button
                                                        variant="ghost"
                                                        size="icon-sm"
                                                        aria-label={`Actions for ${m.address}`}
                                                    >
                                                        <MoreHorizontal className="size-4" aria-hidden />
                                                    </Button>
                                                </DropdownMenuTrigger>
                                                <DropdownMenuContent align="end">
                                                    <DropdownMenuItem
                                                        onSelect={() => setAction({ kind: 'password', row: m })}
                                                    >
                                                        Reset password
                                                    </DropdownMenuItem>
                                                    <DropdownMenuItem
                                                        onSelect={() => setAction({ kind: 'quota', row: m })}
                                                    >
                                                        Change storage limit
                                                    </DropdownMenuItem>
                                                    {m.status === 'suspended' ? (
                                                        <DropdownMenuItem
                                                            onSelect={() => setAction({ kind: 'enable', row: m })}
                                                        >
                                                            Enable
                                                        </DropdownMenuItem>
                                                    ) : (
                                                        <DropdownMenuItem
                                                            onSelect={() => setAction({ kind: 'suspend', row: m })}
                                                        >
                                                            Suspend…
                                                        </DropdownMenuItem>
                                                    )}
                                                    <DropdownMenuItem onSelect={() => setExporting(m.address)}>
                                                        Export mail…
                                                    </DropdownMenuItem>
                                                    <DropdownMenuSeparator />
                                                    <DropdownMenuItem
                                                        variant="destructive"
                                                        onSelect={() => setDeleting(m)}
                                                    >
                                                        Delete mailbox…
                                                    </DropdownMenuItem>
                                                </DropdownMenuContent>
                                            </DropdownMenu>
                                        </td>
                                    </tr>
                                ))}
                                {shown.length === 0 && (
                                    <NoMatchRow
                                        columns={5}
                                        title="No mailboxes match"
                                        onClear={() => {
                                            setDomain('');
                                            setFilter('all');
                                            setSearch('');
                                        }}
                                    />
                                )}
                            </tbody>
                        </table>
                    </div>
                </div>
            )}

            <NewMailbox
                open={creating}
                onOpenChange={setCreating}
                domains={domains}
                quotaPresets={quotaPresets}
                preferred={domain}
                davHost={davHost}
            />
            <DeleteMailbox mailbox={deleting} onClose={() => setDeleting(null)} />
            <ResetPassword row={action?.kind === 'password' ? action.row : null} onClose={() => setAction(null)} />
            <ChangeQuota
                row={action?.kind === 'quota' ? action.row : null}
                presets={quotaPresets}
                onClose={() => setAction(null)}
            />
            <Suspend row={action?.kind === 'suspend' ? action.row : null} onClose={() => setAction(null)} />
            <Enable row={action?.kind === 'enable' ? action.row : null} onClose={() => setAction(null)} />
            <ExportMail
                address={exporting}
                latest={exporting ? latestExport(exports, exporting) : undefined}
                onClose={() => setExporting(null)}
            />
        </AppLayout>
    );
}

function Status({ row }: { row: MailboxRow }) {
    if (row.server.state === 'applying') {
        return <StatusMark tone="warn">Setting up</StatusMark>;
    }
    if (row.server.state === 'failed') {
        return (
            <span className="flex flex-col">
                <StatusMark tone="bad">Not applied</StatusMark>
                {row.server.message && <span className="text-xs text-muted-foreground">{row.server.message}</span>}
            </span>
        );
    }

    return row.status === 'suspended' ? (
        <span className="flex flex-col">
            <StatusMark tone="bad">Suspended</StatusMark>
            {row.suspendedReason && <span className="text-xs text-muted-foreground">{row.suspendedReason}</span>}
        </span>
    ) : (
        <StatusMark tone="ok">Active</StatusMark>
    );
}

function NewMailbox({
    open,
    onOpenChange,
    domains,
    quotaPresets,
    preferred,
    davHost,
}: {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    domains: DomainOption[];
    quotaPresets: number[];
    preferred: string;
    davHost: string | null;
}) {
    const form = useForm({
        local_part: '',
        domain: preferred || (domains[0]?.name ?? ''),
        display_name: '',
        password: '',
        quota_gb: 5,
    });
    const chosen = domains.find((d) => d.name === form.data.domain);
    const free = chosen ? chosen.quotaGb - chosen.allocatedGb : 0;

    async function suggest() {
        form.setData('password', await suggestPassword());
    }

    useEffect(() => {
        if (open) {
            form.reset();
            form.clearErrors();
            if (preferred) {
                form.setData('domain', preferred);
            }
            void suggest();
        }
        // Only when the panel opens.
    }, [open]);

    function submit(event: React.FormEvent) {
        event.preventDefault();
        form.post('/mailboxes', { preserveScroll: true, onSuccess: () => onOpenChange(false) });
    }

    return (
        <Sheet open={open} onOpenChange={onOpenChange}>
            <SheetContent aria-describedby="new-mailbox-help">
                <form onSubmit={submit} className="flex h-full flex-col">
                    <div className="flex flex-col gap-1 border-b px-6 py-5">
                        <SheetTitle className="text-[17px] font-semibold">New mailbox</SheetTitle>
                        <SheetDescription id="new-mailbox-help" className="text-[13px] text-muted-foreground">
                            Creates the login on the mail server, then its calendar and address book.
                        </SheetDescription>
                    </div>
                    <div className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-5">
                        <fieldset className="flex flex-col gap-1.5">
                            <legend className="mb-1.5 text-[13px] font-medium">Address</legend>
                            <div className="flex items-center gap-1.5">
                                <Input
                                    aria-label="Local part"
                                    value={form.data.local_part}
                                    onChange={(event) => form.setData('local_part', event.target.value)}
                                    placeholder="rudo"
                                    autoComplete="off"
                                    spellCheck={false}
                                    required
                                    autoFocus
                                    className="min-w-0 flex-1 font-mono"
                                    aria-invalid={form.errors.local_part ? true : undefined}
                                />
                                <span className="font-mono text-muted-foreground">@</span>
                                <select
                                    aria-label="Domain"
                                    value={form.data.domain}
                                    onChange={(event) => form.setData('domain', event.target.value)}
                                    className="h-9 max-w-[220px] rounded-md border border-input bg-card px-2 font-mono text-[13px]"
                                >
                                    {domains.map((d) => (
                                        <option key={d.name} value={d.name}>
                                            {d.name}
                                        </option>
                                    ))}
                                </select>
                            </div>
                            <FieldError message={form.errors.local_part ?? form.errors.domain} />
                        </fieldset>

                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="display_name">Display name</Label>
                            <Input
                                id="display_name"
                                value={form.data.display_name}
                                onChange={(event) => form.setData('display_name', event.target.value)}
                                placeholder="Rudo Moyo"
                            />
                            <FieldError message={form.errors.display_name} />
                        </div>

                        <PasswordField
                            value={form.data.password}
                            onChange={(value) => form.setData('password', value)}
                            error={form.errors.password}
                            help="Five random words, about 64 bits. Copy it now: once this panel closes, only the hash is kept and nobody can show it again."
                        />

                        <div className="flex flex-col gap-1.5">
                            <QuotaPicker
                                presets={quotaPresets}
                                value={form.data.quota_gb}
                                free={free}
                                onChange={(gb) => form.setData('quota_gb', gb)}
                                error={form.errors.quota_gb}
                            />
                            {chosen && (
                                <p className="text-xs text-muted-foreground">
                                    {chosen.name} has {free} GB unallocated of its {chosen.quotaGb} GB plan.
                                </p>
                            )}
                        </div>

                        <div className="flex flex-col gap-1.5">
                            <span className="text-[13px] font-medium">Also created</span>
                            <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-[13px]">
                                <dt className="text-muted-foreground">Calendar</dt>
                                <dd>Personal</dd>
                                <dt className="text-muted-foreground">Address book</dt>
                                <dd>Contacts</dd>
                                {davHost && (
                                    <>
                                        <dt className="text-muted-foreground">Same login at</dt>
                                        <dd className="font-mono">{davHost}</dd>
                                    </>
                                )}
                            </dl>
                        </div>
                    </div>
                    <div className="flex justify-end gap-2 border-t px-6 py-4">
                        <SheetClose asChild>
                            <Button type="button" variant="outline">
                                Cancel
                            </Button>
                        </SheetClose>
                        <Button type="submit" disabled={form.processing || !form.data.password}>
                            {form.processing ? 'Creating…' : 'Create mailbox'}
                        </Button>
                    </div>
                </form>
            </SheetContent>
        </Sheet>
    );
}

function DeleteMailbox({ mailbox, onClose }: { mailbox: MailboxRow | null; onClose: () => void }) {
    const [typed, setTyped] = useState('');
    const [busy, setBusy] = useState(false);
    const { errors } = usePage<{ errors: Record<string, string> }>().props;

    return (
        <Dialog
            open={mailbox !== null}
            onOpenChange={(open) => {
                if (!open) {
                    setTyped('');
                    onClose();
                }
            }}
        >
            {mailbox && (
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>Delete {mailbox.address}?</DialogTitle>
                        <DialogDescription>
                            The login stops working at once and mail sent to this address will bounce. Aliases that also
                            deliver elsewhere stop delivering here. Its calendars and contacts are removed, including
                            calendars it shares with others; the server keeps a copy for 30 days. This can't be undone
                            from the dashboard.
                        </DialogDescription>
                    </DialogHeader>
                    <div className="flex flex-col gap-1.5">
                        <Label htmlFor="confirm-address">Type the address to confirm</Label>
                        <Input
                            id="confirm-address"
                            value={typed}
                            onChange={(event) => setTyped(event.target.value)}
                            autoComplete="off"
                            spellCheck={false}
                            className="font-mono"
                        />
                        <FieldError message={errors.mailbox} />
                    </div>
                    <DialogFooter>
                        <DialogClose asChild>
                            <Button variant="outline">Cancel</Button>
                        </DialogClose>
                        <Button
                            variant="destructive"
                            disabled={typed.trim().toLowerCase() !== mailbox.address || busy}
                            onClick={() => {
                                setBusy(true);
                                router.delete(`/mailboxes/${mailbox.address}`, {
                                    preserveScroll: true,
                                    onFinish: () => setBusy(false),
                                    onSuccess: () => {
                                        setTyped('');
                                        onClose();
                                    },
                                });
                            }}
                        >
                            Delete mailbox
                        </Button>
                    </DialogFooter>
                </DialogContent>
            )}
        </Dialog>
    );
}

function ResetPassword({ row, onClose }: { row: MailboxRow | null; onClose: () => void }) {
    const form = useForm({ password: '' });

    useEffect(() => {
        if (row) {
            form.reset();
            form.clearErrors();
            void suggestPassword().then((password) => form.setData('password', password));
        }
        // Only when the dialog opens.
    }, [row]);

    return (
        <Dialog open={row !== null} onOpenChange={(open) => !open && onClose()}>
            {row && (
                <DialogContent>
                    <form
                        className="flex flex-col gap-4"
                        onSubmit={(event) => {
                            event.preventDefault();
                            form.put(`/mailboxes/${row.address}/password`, {
                                preserveScroll: true,
                                onSuccess: onClose,
                            });
                        }}
                    >
                        <DialogHeader>
                            <DialogTitle>Reset password</DialogTitle>
                            <DialogDescription className="font-mono">{row.address}</DialogDescription>
                        </DialogHeader>
                        <PasswordField
                            value={form.data.password}
                            onChange={(value) => form.setData('password', value)}
                            error={form.errors.password}
                            help="Copy it before saving; it can't be shown again. The same password is used for calendars and contacts. Phones and mail apps ask for it the next time they connect."
                        />
                        <DialogFooter>
                            <DialogClose asChild>
                                <Button type="button" variant="outline">
                                    Cancel
                                </Button>
                            </DialogClose>
                            <Button type="submit" disabled={form.processing || !form.data.password}>
                                Set password
                            </Button>
                        </DialogFooter>
                    </form>
                </DialogContent>
            )}
        </Dialog>
    );
}

function ChangeQuota({ row, presets, onClose }: { row: MailboxRow | null; presets: number[]; onClose: () => void }) {
    const form = useForm({ quota_gb: 0 });

    useEffect(() => {
        if (row) {
            form.clearErrors();
            form.setData('quota_gb', row.quotaGb);
        }
        // Only when the dialog opens.
    }, [row]);

    const choices = row ? [...new Set([...presets, row.quotaGb])].sort((a, b) => a - b) : presets;

    return (
        <Dialog open={row !== null} onOpenChange={(open) => !open && onClose()}>
            {row && (
                <DialogContent>
                    <form
                        className="flex flex-col gap-4"
                        onSubmit={(event) => {
                            event.preventDefault();
                            form.put(`/mailboxes/${row.address}/quota`, { preserveScroll: true, onSuccess: onClose });
                        }}
                    >
                        <DialogHeader>
                            <DialogTitle>Change storage limit</DialogTitle>
                            <DialogDescription className="font-mono">{row.address}</DialogDescription>
                        </DialogHeader>
                        <QuotaPicker
                            presets={choices}
                            value={form.data.quota_gb}
                            free={row.roomGb}
                            onChange={(gb) => form.setData('quota_gb', gb)}
                            error={form.errors.quota_gb}
                        />
                        <p className="text-xs text-muted-foreground">
                            Up to {row.roomGb} GB fits in {row.domain}&apos;s plan. A limit below what is already stored
                            stops new mail arriving; it never deletes mail.
                        </p>
                        <DialogFooter>
                            <DialogClose asChild>
                                <Button type="button" variant="outline">
                                    Cancel
                                </Button>
                            </DialogClose>
                            <Button type="submit" disabled={form.processing || form.data.quota_gb === row.quotaGb}>
                                Save limit
                            </Button>
                        </DialogFooter>
                    </form>
                </DialogContent>
            )}
        </Dialog>
    );
}

function Suspend({ row, onClose }: { row: MailboxRow | null; onClose: () => void }) {
    const form = useForm({ reason: '' });

    useEffect(() => {
        if (row) {
            form.reset();
            form.clearErrors();
        }
        // Only when the dialog opens.
    }, [row]);

    return (
        <Dialog open={row !== null} onOpenChange={(open) => !open && onClose()}>
            {row && (
                <DialogContent>
                    <form
                        className="flex flex-col gap-4"
                        onSubmit={(event) => {
                            event.preventDefault();
                            form.post(`/mailboxes/${row.address}/suspension`, {
                                preserveScroll: true,
                                onSuccess: onClose,
                            });
                        }}
                    >
                        <DialogHeader>
                            <DialogTitle>Suspend {row.address}?</DialogTitle>
                            <DialogDescription>
                                Signing in and sending stop. Mail sent to it still arrives and waits in the mailbox.
                                Nothing is deleted; Enable puts everything back.
                            </DialogDescription>
                        </DialogHeader>
                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="reason">Reason (optional)</Label>
                            <Input
                                id="reason"
                                value={form.data.reason}
                                onChange={(event) => form.setData('reason', event.target.value)}
                                placeholder="Left the company"
                                maxLength={200}
                            />
                            <FieldError message={form.errors.reason} />
                        </div>
                        <DialogFooter>
                            <DialogClose asChild>
                                <Button type="button" variant="outline">
                                    Cancel
                                </Button>
                            </DialogClose>
                            <Button type="submit" variant="destructive" disabled={form.processing}>
                                Suspend
                            </Button>
                        </DialogFooter>
                    </form>
                </DialogContent>
            )}
        </Dialog>
    );
}

function Enable({ row, onClose }: { row: MailboxRow | null; onClose: () => void }) {
    const [busy, setBusy] = useState(false);

    return (
        <Dialog open={row !== null} onOpenChange={(open) => !open && onClose()}>
            {row && (
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>Enable {row.address}?</DialogTitle>
                        <DialogDescription>
                            It can sign in and send again with its current password, and sees the mail that arrived
                            while it was suspended.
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
                                router.delete(`/mailboxes/${row.address}/suspension`, {
                                    preserveScroll: true,
                                    onFinish: () => setBusy(false),
                                    onSuccess: onClose,
                                });
                            }}
                        >
                            Enable
                        </Button>
                    </DialogFooter>
                </DialogContent>
            )}
        </Dialog>
    );
}
