import { router } from '@inertiajs/react';
import { KeyRound, LogOut, Moon, Sun } from 'lucide-react';

import {
    CommandDialog,
    CommandEmpty,
    CommandGroup,
    CommandInput,
    CommandItem,
    CommandList,
} from '@/components/ui/command';
import { useTheme } from '@/hooks/use-theme';
import { navigationFor } from '@/lib/navigation';
import type { SignedInUser } from '@/types';

interface Props {
    user: SignedInUser;
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

/** Ctrl K. Pages and actions for now; domains, mailboxes, aliases and senders join as those pages land. */
export function CommandPalette({ user, open, onOpenChange }: Props) {
    const { resolved, setTheme } = useTheme();

    function run(action: () => void) {
        onOpenChange(false);
        action();
    }

    return (
        <CommandDialog
            open={open}
            onOpenChange={onOpenChange}
            title="Search"
            description="Search pages and actions"
            showCloseButton={false}
            className="top-[20%] translate-y-0 sm:max-w-[560px]"
        >
            <CommandInput placeholder="Search pages and actions" />
            <CommandList>
                <CommandEmpty>Nothing matches. Try a page name like “Logs”.</CommandEmpty>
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
                <span>
                    <span className="font-mono">Esc</span> close
                </span>
            </div>
        </CommandDialog>
    );
}
