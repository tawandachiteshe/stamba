import { router } from '@inertiajs/react';
import { AtSign, Globe, Inbox, KeyRound, LogOut, Moon, Plus, RefreshCw, Send, Sun } from 'lucide-react';
import { useEffect, useState } from 'react';

import {
    CommandDialog,
    CommandEmpty,
    CommandGroup,
    CommandInput,
    CommandItem,
    CommandList,
} from '@/components/ui/command';
import { useTheme } from '@/hooks/use-theme';
import { getJson } from '@/lib/http';
import { navigationFor } from '@/lib/navigation';
import type { SignedInUser } from '@/types';

interface Results {
    domains: { name: string; failing: string[] }[];
    mailboxes: { address: string; displayName: string | null }[];
    aliases: { address: string; destinations: string[] }[];
    senders: { id: number; name: string; login: string; revoked: boolean }[];
}

const NONE: Results = { domains: [], mailboxes: [], aliases: [], senders: [] };
/** Wait for a pause in typing before asking the server. */
const DEBOUNCE_MS = 150;
/** As `MIN_QUERY_CHARS` in `src/http/handlers/search.rs`. */
const MIN_CHARS = 2;

interface Props {
    user: SignedInUser;
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

/** What the server finds for the typed text, for whoever is signed in. */
function useSearch(query: string): Results {
    const [results, setResults] = useState<{ query: string; found: Results }>({ query: '', found: NONE });
    const needle = query.trim();

    useEffect(() => {
        if (needle.length < MIN_CHARS) {
            return;
        }
        let current = true;
        const timer = setTimeout(() => {
            getJson<Results>(`/search?q=${encodeURIComponent(needle)}`)
                .then((found) => current && setResults({ query: needle, found }))
                .catch(() => current && setResults({ query: needle, found: NONE }));
        }, DEBOUNCE_MS);

        return () => {
            current = false;
            clearTimeout(timer);
        };
    }, [needle]);

    return needle.length >= MIN_CHARS && results.query === needle ? results.found : NONE;
}

/** Ctrl K: pages, actions, and the domains, mailboxes, aliases and senders the user may see. */
export function CommandPalette({ user, open, onOpenChange }: Props) {
    const { resolved, setTheme } = useTheme();
    const [query, setQuery] = useState('');
    const found = useSearch(query);
    const domain = found.domains[0]?.name;

    useEffect(() => {
        if (!open) setQuery('');
    }, [open]);

    function run(action: () => void) {
        onOpenChange(false);
        action();
    }

    return (
        <CommandDialog
            open={open}
            onOpenChange={onOpenChange}
            title="Search"
            description="Search domains, mailboxes, aliases, senders and actions"
            showCloseButton={false}
            className="top-[20%] translate-y-0 sm:max-w-[560px]"
        >
            <CommandInput value={query} onValueChange={setQuery} placeholder="Search domains, mailboxes, aliases…" />
            <CommandList>
                <CommandEmpty>
                    {query.trim().length < MIN_CHARS
                        ? 'Type at least two letters.'
                        : 'Nothing matches. Try part of an address or a domain name.'}
                </CommandEmpty>
                {found.domains.length > 0 && (
                    <CommandGroup heading="Domains">
                        {found.domains.map((d) => (
                            <CommandItem
                                key={d.name}
                                value={`domain ${d.name}`}
                                keywords={[query]}
                                onSelect={() => run(() => router.visit(`/domains/${d.name}`))}
                            >
                                <Globe />
                                <span className="font-mono text-[13px]">{d.name}</span>
                                {d.failing.length > 0 && (
                                    <span className="ml-auto text-xs text-danger">
                                        {d.failing.map((p) => p.toUpperCase()).join(', ')} failing
                                    </span>
                                )}
                            </CommandItem>
                        ))}
                    </CommandGroup>
                )}
                {found.mailboxes.length > 0 && (
                    <CommandGroup heading="Mailboxes">
                        {found.mailboxes.map((m) => (
                            <CommandItem
                                key={m.address}
                                value={`mailbox ${m.address}`}
                                keywords={[query]}
                                onSelect={() =>
                                    run(() => router.visit(`/mailboxes?q=${encodeURIComponent(m.address)}`))
                                }
                            >
                                <Inbox />
                                <span className="font-mono text-[13px]">{m.address}</span>
                                {m.displayName && (
                                    <span className="ml-auto text-xs text-muted-foreground">{m.displayName}</span>
                                )}
                            </CommandItem>
                        ))}
                    </CommandGroup>
                )}
                {found.aliases.length > 0 && (
                    <CommandGroup heading="Aliases">
                        {found.aliases.map((a) => (
                            <CommandItem
                                key={a.address}
                                value={`alias ${a.address}`}
                                keywords={[query]}
                                onSelect={() => run(() => router.visit(`/aliases?q=${encodeURIComponent(a.address)}`))}
                            >
                                <AtSign />
                                <span className="font-mono text-[13px]">{a.address}</span>
                                <span className="ml-auto truncate text-xs text-muted-foreground">
                                    to {a.destinations.slice(0, 2).join(', ')}
                                    {a.destinations.length > 2 && ` and ${a.destinations.length - 2} more`}
                                </span>
                            </CommandItem>
                        ))}
                    </CommandGroup>
                )}
                {found.senders.length > 0 && (
                    <CommandGroup heading="Senders">
                        {found.senders.map((s) => (
                            <CommandItem
                                key={s.id}
                                value={`sender ${s.id} ${s.name}`}
                                keywords={[query]}
                                onSelect={() => run(() => router.visit(`/sending/${s.id}`))}
                            >
                                <Send />
                                {s.name}
                                <span className="ml-auto text-xs text-muted-foreground">
                                    {s.revoked ? 'Revoked' : <span className="font-mono">{s.login}</span>}
                                </span>
                            </CommandItem>
                        ))}
                    </CommandGroup>
                )}
                <CommandGroup heading="Pages">
                    {navigationFor(user.role)
                        .filter((item) => item.built)
                        .map((item) => (
                            <CommandItem key={item.href} onSelect={() => run(() => router.visit(item.href))}>
                                <item.icon />
                                {item.title}
                            </CommandItem>
                        ))}
                </CommandGroup>
                <CommandGroup heading="Actions">
                    {domain && (
                        <>
                            <CommandItem
                                value={`new mailbox on ${domain}`}
                                keywords={[query]}
                                onSelect={() => run(() => router.visit(`/mailboxes?new=${encodeURIComponent(domain)}`))}
                            >
                                <Plus />
                                New mailbox on {domain}
                            </CommandItem>
                            <CommandItem
                                value={`recheck dns for ${domain}`}
                                keywords={[query]}
                                onSelect={() =>
                                    run(() =>
                                        router.post(`/domains/${domain}/dns-checks`, {}, { preserveScroll: true }),
                                    )
                                }
                            >
                                <RefreshCw />
                                Recheck DNS for {domain}
                            </CommandItem>
                        </>
                    )}
                    <CommandItem onSelect={() => run(() => setTheme(resolved === 'dark' ? 'light' : 'dark'))}>
                        {resolved === 'dark' ? <Sun /> : <Moon />}
                        Switch to {resolved === 'dark' ? 'light' : 'dark'} theme
                    </CommandItem>
                    <CommandItem onSelect={() => run(() => router.visit('/settings/two-factor'))}>
                        <KeyRound />
                        Two-step sign-in
                    </CommandItem>
                    <CommandItem onSelect={() => run(() => router.post('/logout'))}>
                        <LogOut />
                        Sign out
                    </CommandItem>
                </CommandGroup>
            </CommandList>
            <div className="flex gap-4 border-t px-3.5 py-2 text-xs text-muted-foreground">
                <span>
                    <span className="font-mono">↑↓</span> move
                </span>
                <span>
                    <span className="font-mono">Enter</span> open
                </span>
                <span className="ml-auto">Only what you're allowed to manage</span>
            </div>
        </CommandDialog>
    );
}
