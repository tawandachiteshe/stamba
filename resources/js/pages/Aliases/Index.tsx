import { Link, router, useForm } from '@inertiajs/react';
import { MoreHorizontal, Plus, Search, X } from 'lucide-react';
import { useEffect, useState } from 'react';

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
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { Sheet, SheetClose, SheetContent, SheetDescription, SheetTitle } from '@/components/ui/sheet';
import { EmptyState, NoMatchRow } from '@/components/empty-state';
import AppLayout, { PageHeader } from '@/layouts/AppLayout';
import { cn } from '@/lib/utils';

type ServerState = { state: 'ready' } | { state: 'applying' } | { state: 'failed'; message: string | null };

interface AliasRow {
    id: number;
    address: string;
    domain: string;
    catchAll: boolean;
    destinations: { address: string; external: boolean }[];
    server: ServerState;
    createdAt: string;
}

interface Props {
    aliases: AliasRow[];
    domains: string[];
    mailboxes: string[];
}

type Filter = 'all' | 'outside' | 'catchAll';

const FILTERS: { id: Filter; label: string; test: (a: AliasRow) => boolean }[] = [
    { id: 'all', label: 'All', test: () => true },
    { id: 'outside', label: 'Forwards outside', test: (a) => a.destinations.some((d) => d.external) },
    { id: 'catchAll', label: 'Catch-all', test: (a) => a.catchAll },
];

function day(iso: string): string {
    return new Date(iso).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric' });
}

export default function AliasesIndex({ aliases, domains, mailboxes }: Props) {
    const [domain, setDomain] = useState('');
    const [filter, setFilter] = useState<Filter>('all');
    // Ctrl K links here with `?q=` to show one alias.
    const [search, setSearch] = useState(() => new URLSearchParams(window.location.search).get('q') ?? '');
    const [editing, setEditing] = useState<AliasRow | 'new' | null>(null);
    const [deleting, setDeleting] = useState<AliasRow | null>(null);

    const inDomain = domain ? aliases.filter((a) => a.domain === domain) : aliases;
    const needle = search.trim().toLowerCase();
    const shown = inDomain
        .filter(FILTERS.find((f) => f.id === filter)!.test)
        .filter((a) => !needle || a.address.includes(needle) || a.destinations.some((d) => d.address.includes(needle)));
    const anyExternal = shown.some((a) => a.destinations.some((d) => d.external));

    return (
        <AppLayout title="Aliases">
            <PageHeader
                title="Aliases"
                description={
                    domains.length === 0
                        ? 'Add a domain first; aliases live on a domain.'
                        : 'Addresses with no inbox of their own. Mail to them goes to one or more destinations.'
                }
                actions={
                    domains.length > 0 && (
                        <Button onClick={() => setEditing('new')}>
                            <Plus aria-hidden />
                            New alias
                        </Button>
                    )
                }
            />

            {aliases.length === 0 ? (
                <EmptyState
                    title="No aliases yet"
                    action={
                        domains.length > 0 ? (
                            <Button onClick={() => setEditing('new')}>
                                <Plus aria-hidden />
                                New alias
                            </Button>
                        ) : (
                            <Button asChild variant="outline">
                                <Link href="/domains">Go to Domains</Link>
                            </Button>
                        )
                    }
                >
                    Use one for a shared address like info@ or accounts@, so several people get the same mail without
                    sharing a password.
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
                            {domains.map((name) => (
                                <option key={name} value={name}>
                                    {name}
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
                            <span className="sr-only">Search aliases</span>
                            <input
                                type="search"
                                value={search}
                                onChange={(event) => setSearch(event.target.value)}
                                placeholder="Search aliases"
                                className="w-full bg-transparent text-[13px] text-foreground outline-none"
                            />
                        </label>
                    </div>

                    <div className="overflow-x-auto rounded-lg border bg-card">
                        <table className="w-full border-collapse text-left">
                            <thead className="text-xs text-muted-foreground">
                                <tr className="border-b">
                                    <th className="h-9 px-3 font-medium">Alias</th>
                                    <th className="h-9 px-3 font-medium">Delivers to</th>
                                    <th className="h-9 px-3 font-medium">Created</th>
                                    <th className="h-9 w-12 px-3">
                                        <span className="sr-only">Actions</span>
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {shown.map((a) => (
                                    <tr key={a.id} className="border-b align-top last:border-b-0">
                                        <td className="px-3 py-3">
                                            <div className="flex flex-col gap-0.5">
                                                <span className="font-mono text-[13.5px] font-medium">{a.address}</span>
                                                {a.catchAll && (
                                                    <span className="text-xs text-muted-foreground">
                                                        Catch-all: any address without its own mailbox
                                                    </span>
                                                )}
                                                <Progress server={a.server} />
                                            </div>
                                        </td>
                                        <td className="px-3 py-3">
                                            <ul className="flex flex-col gap-0.5">
                                                {a.destinations.map((d) => (
                                                    <li key={d.address} className="flex items-baseline gap-2">
                                                        <span className="font-mono text-[13px]">{d.address}</span>
                                                        {d.external && (
                                                            <span className="text-xs text-muted-foreground">
                                                                outside
                                                            </span>
                                                        )}
                                                    </li>
                                                ))}
                                            </ul>
                                        </td>
                                        <td className="px-3 py-3 text-[13px] whitespace-nowrap">{day(a.createdAt)}</td>
                                        <td className="px-3 py-2">
                                            <DropdownMenu>
                                                <DropdownMenuTrigger asChild>
                                                    <Button
                                                        variant="ghost"
                                                        size="icon-sm"
                                                        aria-label={`Actions for ${a.address}`}
                                                    >
                                                        <MoreHorizontal className="size-4" aria-hidden />
                                                    </Button>
                                                </DropdownMenuTrigger>
                                                <DropdownMenuContent align="end">
                                                    <DropdownMenuItem onSelect={() => setEditing(a)}>
                                                        Edit destinations
                                                    </DropdownMenuItem>
                                                    <DropdownMenuItem
                                                        variant="destructive"
                                                        onSelect={() => setDeleting(a)}
                                                    >
                                                        Delete alias…
                                                    </DropdownMenuItem>
                                                </DropdownMenuContent>
                                            </DropdownMenu>
                                        </td>
                                    </tr>
                                ))}
                                {shown.length === 0 && (
                                    <NoMatchRow
                                        columns={4}
                                        title="No aliases match"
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
                    {anyExternal && (
                        <p className="max-w-[640px] text-xs text-muted-foreground">
                            Mail forwarded outside still passes SPF at the other end, because the server rewrites the
                            sender address on the way out (SRS).
                        </p>
                    )}
                </div>
            )}

            <AliasSheet
                editing={editing}
                onClose={() => setEditing(null)}
                domains={domains}
                mailboxes={mailboxes}
                preferred={domain}
            />
            <DeleteAlias alias={deleting} onClose={() => setDeleting(null)} />
        </AppLayout>
    );
}

function Progress({ server }: { server: ServerState }) {
    if (server.state === 'applying') {
        return <StatusMark tone="warn">Setting up</StatusMark>;
    }
    if (server.state === 'failed') {
        return (
            <span className="flex flex-col">
                <StatusMark tone="bad">Not applied</StatusMark>
                {server.message && <span className="text-xs text-muted-foreground">{server.message}</span>}
            </span>
        );
    }

    return null;
}

function AliasSheet({
    editing,
    onClose,
    domains,
    mailboxes,
    preferred,
}: {
    editing: AliasRow | 'new' | null;
    onClose: () => void;
    domains: string[];
    mailboxes: string[];
    preferred: string;
}) {
    const existing = editing !== null && editing !== 'new' ? editing : null;
    const form = useForm<{ local_part: string; domain: string; destinations: string[] }>({
        local_part: '',
        domain: preferred || (domains[0] ?? ''),
        destinations: [],
    });
    const [draft, setDraft] = useState('');

    useEffect(() => {
        if (editing === null) {
            return;
        }
        form.clearErrors();
        setDraft('');
        form.setData({
            local_part: '',
            domain: existing?.domain ?? (preferred || (domains[0] ?? '')),
            destinations: existing?.destinations.map((d) => d.address) ?? [],
        });
        // Only when the panel opens.
    }, [editing]);

    function add() {
        const value = draft.trim().toLowerCase();
        if (value && !form.data.destinations.includes(value)) {
            form.setData('destinations', [...form.data.destinations, value]);
        }
        setDraft('');
    }

    function submit(event: React.FormEvent) {
        event.preventDefault();
        // A typed but unadded address is what the person meant to add.
        const pending = draft.trim().toLowerCase();
        if (pending && !form.data.destinations.includes(pending)) {
            form.transform((data) => ({ ...data, destinations: [...data.destinations, pending] }));
        } else {
            form.transform((data) => data);
        }
        const options = { preserveScroll: true, onSuccess: onClose };
        if (existing) {
            form.put(`/aliases/${existing.id}`, options);
        } else {
            form.post('/aliases', options);
        }
    }

    const suggestions = mailboxes.filter((m) => !form.data.destinations.includes(m));

    return (
        <Sheet open={editing !== null} onOpenChange={(open) => !open && onClose()}>
            <SheetContent aria-describedby="alias-help">
                <form onSubmit={submit} className="flex h-full flex-col">
                    <div className="flex flex-col gap-1 border-b px-6 py-5">
                        <SheetTitle className="text-[17px] font-semibold">
                            {existing ? existing.address : 'New alias'}
                        </SheetTitle>
                        <SheetDescription id="alias-help" className="text-[13px] text-muted-foreground">
                            Mail to the alias is copied to every destination. Nothing is stored at the alias itself.
                        </SheetDescription>
                    </div>
                    <div className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-5">
                        {!existing && (
                            <fieldset className="flex flex-col gap-1.5">
                                <legend className="mb-1.5 text-[13px] font-medium">Alias</legend>
                                <div className="flex items-center gap-1.5">
                                    <Input
                                        aria-label="Local part"
                                        value={form.data.local_part}
                                        onChange={(event) => form.setData('local_part', event.target.value)}
                                        placeholder="info"
                                        autoComplete="off"
                                        spellCheck={false}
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
                                        {domains.map((name) => (
                                            <option key={name} value={name}>
                                                {name}
                                            </option>
                                        ))}
                                    </select>
                                </div>
                                <FieldError message={form.errors.local_part ?? form.errors.domain} />
                                <p className="text-xs text-muted-foreground">
                                    Leave the left side empty to make a catch-all for the whole domain. A catch-all
                                    collects a lot of spam, so most domains don't have one.
                                </p>
                            </fieldset>
                        )}

                        <fieldset className="flex flex-col gap-1.5">
                            <legend className="mb-1.5 text-[13px] font-medium">Destinations</legend>
                            {form.data.destinations.length > 0 && (
                                <ul className="flex flex-col rounded-md border">
                                    {form.data.destinations.map((address) => (
                                        <li
                                            key={address}
                                            className="flex h-9 items-center justify-between gap-2 border-b pr-1 pl-3 last:border-b-0"
                                        >
                                            <span className="truncate font-mono text-[13px]">{address}</span>
                                            <Button
                                                type="button"
                                                variant="ghost"
                                                size="icon-sm"
                                                aria-label={`Remove ${address}`}
                                                onClick={() =>
                                                    form.setData(
                                                        'destinations',
                                                        form.data.destinations.filter((d) => d !== address),
                                                    )
                                                }
                                            >
                                                <X className="size-3.5" aria-hidden />
                                            </Button>
                                        </li>
                                    ))}
                                </ul>
                            )}
                            <div className="flex gap-1.5">
                                <Input
                                    aria-label="Add destination"
                                    list="mailbox-suggestions"
                                    value={draft}
                                    onChange={(event) => setDraft(event.target.value)}
                                    onKeyDown={(event) => {
                                        if (event.key === 'Enter') {
                                            event.preventDefault();
                                            add();
                                        }
                                    }}
                                    placeholder={mailboxes[0] ?? `someone@${form.data.domain}`}
                                    autoComplete="off"
                                    spellCheck={false}
                                    className="min-w-0 flex-1 font-mono text-[13px]"
                                    aria-invalid={form.errors.destinations ? true : undefined}
                                />
                                <Button type="button" variant="outline" onClick={add} disabled={!draft.trim()}>
                                    Add
                                </Button>
                            </div>
                            <datalist id="mailbox-suggestions">
                                {suggestions.map((m) => (
                                    <option key={m} value={m} />
                                ))}
                            </datalist>
                            <FieldError message={form.errors.destinations} />
                            <p className="text-xs text-muted-foreground">
                                Mailboxes on this server, or any outside address.
                            </p>
                        </fieldset>
                    </div>
                    <div className="flex justify-end gap-2 border-t px-6 py-4">
                        <SheetClose asChild>
                            <Button type="button" variant="outline">
                                Cancel
                            </Button>
                        </SheetClose>
                        <Button
                            type="submit"
                            disabled={form.processing || (form.data.destinations.length === 0 && !draft.trim())}
                        >
                            {existing ? 'Save destinations' : 'Create alias'}
                        </Button>
                    </div>
                </form>
            </SheetContent>
        </Sheet>
    );
}

function DeleteAlias({ alias, onClose }: { alias: AliasRow | null; onClose: () => void }) {
    const [busy, setBusy] = useState(false);

    return (
        <Dialog open={alias !== null} onOpenChange={(open) => !open && onClose()}>
            {alias && (
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>Delete {alias.address}?</DialogTitle>
                        <DialogDescription>
                            {alias.catchAll
                                ? `Mail to addresses at ${alias.domain} that have no mailbox will bounce again.`
                                : 'Mail sent to this address will bounce. The destination mailboxes are not touched.'}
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
                                router.delete(`/aliases/${alias.id}`, {
                                    preserveScroll: true,
                                    onFinish: () => setBusy(false),
                                    onSuccess: onClose,
                                });
                            }}
                        >
                            Delete alias
                        </Button>
                    </DialogFooter>
                </DialogContent>
            )}
        </Dialog>
    );
}
