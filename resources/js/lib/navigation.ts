import {
    CalendarDays,
    Globe,
    Inbox,
    LayoutGrid,
    ListTree,
    type LucideIcon,
    Send,
    ShieldCheck,
    SlidersHorizontal,
    Split,
} from 'lucide-react';

import type { Role } from '@/types';

export interface NavItem {
    title: string;
    href: string;
    icon: LucideIcon;
    /** False until the page exists (docs/PLAN.md); shown greyed out so the menu keeps its shape. */
    built: boolean;
}

const admin: NavItem[] = [
    { title: 'Overview', href: '/', icon: LayoutGrid, built: true },
    { title: 'Domains', href: '/domains', icon: Globe, built: false },
    { title: 'Mailboxes', href: '/mailboxes', icon: Inbox, built: false },
    { title: 'Aliases', href: '/aliases', icon: Split, built: false },
    { title: 'Sending', href: '/sending', icon: Send, built: false },
    { title: 'Calendars', href: '/calendars', icon: CalendarDays, built: false },
    { title: 'Logs', href: '/logs', icon: ListTree, built: false },
    { title: 'Settings', href: '/settings', icon: SlidersHorizontal, built: false },
];

// Domain owners get no Domains list, Settings or server details (Dialogs.dc.html)...
const domainOwner: NavItem[] = [
    { title: 'Overview', href: '/', icon: LayoutGrid, built: true },
    { title: 'Mailboxes', href: '/mailboxes', icon: Inbox, built: false },
    { title: 'Aliases', href: '/aliases', icon: Split, built: false },
    { title: 'Sending', href: '/sending', icon: Send, built: false },
    { title: 'Calendars', href: '/calendars', icon: CalendarDays, built: false },
    { title: 'Logs', href: '/logs', icon: ListTree, built: false },
    { title: 'DNS health', href: '/dns-health', icon: ShieldCheck, built: false },
];

export function navigationFor(role: Role): NavItem[] {
    return role === 'admin' ? admin : domainOwner;
}

export function isCurrent(item: NavItem, url: string): boolean {
    const path = url.split('?')[0];

    return item.href === '/' ? path === '/' : path === item.href || path.startsWith(`${item.href}/`);
}
