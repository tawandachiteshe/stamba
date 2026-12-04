import { Link, usePage } from '@inertiajs/react';
import { Search } from 'lucide-react';

import { UserMenu } from '@/components/user-menu';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { isCurrent, navigationFor, type NavItem } from '@/lib/navigation';
import { cn } from '@/lib/utils';
import type { SharedProps, SignedInUser } from '@/types';

export function AppSidebar({ user, onSearch }: { user: SignedInUser; onSearch: () => void }) {
    const { url } = usePage();

    return (
        <aside className="flex w-full flex-col gap-5 border-b bg-sidebar px-3 py-4 min-[900px]:sticky min-[900px]:top-0 min-[900px]:h-screen min-[900px]:w-[232px] min-[900px]:shrink-0 min-[900px]:overflow-y-auto min-[900px]:border-r min-[900px]:border-b-0">
            <SidebarHeader user={user} />
            <button
                type="button"
                onClick={onSearch}
                className="flex h-[34px] w-full items-center justify-between rounded-md border border-input bg-card px-3 text-muted-foreground hover:bg-accent"
            >
                <span className="flex items-center gap-2">
                    <Search className="size-[15px]" aria-hidden />
                    Search
                </span>
                <kbd className="text-[11px]">Ctrl K</kbd>
            </button>
            <nav aria-label="Main" className="flex flex-wrap gap-0.5 min-[900px]:flex-col">
                {navigationFor(user.role).map((item) => (
                    <NavLink key={item.href} item={item} current={isCurrent(item, url)} />
                ))}
            </nav>
            <div className="mt-auto hidden border-t pt-2 min-[900px]:block">
                <UserMenu user={user} />
            </div>
            <div className="min-[900px]:hidden">
                <UserMenu user={user} />
            </div>
        </aside>
    );
}

function SidebarHeader({ user }: { user: SignedInUser }) {
    const { name, server, ownedDomains } = usePage<SharedProps>().props;

    if (user.role !== 'admin') {
        return (
            <div className="flex flex-col gap-0.5 px-2.5 py-1">
                <span className="font-semibold">{user.name}</span>
                <span className="truncate font-mono text-xs text-muted-foreground">
                    {ownedDomains.length > 0 ? ownedDomains.join(', ') : 'No domains assigned yet'}
                </span>
            </div>
        );
    }

    const provider = server?.provider ? server.provider.charAt(0).toUpperCase() + server.provider.slice(1) : null;

    return (
        <div className="flex items-center gap-2 px-1 py-1">
            <div className="flex size-[26px] shrink-0 items-center justify-center rounded-[6px] bg-foreground font-mono text-[13px] font-semibold text-background">
                {name.charAt(0).toLowerCase()}
            </div>
            <div className="flex min-w-0 flex-col">
                <span className="truncate font-semibold">{server?.hostname ?? name}</span>
                {server?.publicIp && (
                    <span className="truncate text-xs text-muted-foreground">
                        <span className="font-mono">{server.publicIp}</span>
                        {provider && ` at ${provider}`}
                    </span>
                )}
            </div>
        </div>
    );
}

const navItemClass = 'flex h-[34px] items-center gap-2.5 rounded-md px-2.5 text-muted-foreground';

function NavLink({ item, current }: { item: NavItem; current: boolean }) {
    const Icon = item.icon;

    if (!item.built) {
        return (
            <Tooltip>
                <TooltipTrigger asChild>
                    <span aria-disabled="true" className={cn(navItemClass, 'cursor-default opacity-50')}>
                        <Icon className="size-4" aria-hidden />
                        {item.title}
                    </span>
                </TooltipTrigger>
                <TooltipContent side="right">Not built yet</TooltipContent>
            </Tooltip>
        );
    }

    return (
        <Link
            href={item.href}
            aria-current={current ? 'page' : undefined}
            className={cn(
                navItemClass,
                'hover:bg-sidebar-accent hover:text-foreground',
                current && 'bg-sidebar-accent font-medium text-foreground',
            )}
        >
            <Icon className="size-4" aria-hidden />
            {item.title}
        </Link>
    );
}
