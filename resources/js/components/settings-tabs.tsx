import { Link, usePage } from '@inertiajs/react';

import { cn } from '@/lib/utils';

const TABS = [
    { label: 'People and roles', href: '/settings/people' },
    { label: 'Exports', href: '/settings/exports' },
    { label: 'Server', href: '/settings/server' },
];

/** The three Settings pages, as tabs under the page title (Settings.dc.html). */
export function SettingsTabs() {
    const path = usePage().url.split('?')[0];

    return (
        <nav aria-label="Settings" className="mb-6 flex gap-1 border-b">
            {TABS.map((tab) => {
                const on = path === tab.href;
                return (
                    <Link
                        key={tab.href}
                        href={tab.href}
                        aria-current={on ? 'page' : undefined}
                        className={cn(
                            '-mb-px flex h-[34px] items-center border-b-2 px-3 text-[13px] font-medium hover:text-foreground hover:no-underline',
                            on ? 'border-foreground text-foreground' : 'border-transparent text-muted-foreground',
                        )}
                    >
                        {tab.label}
                    </Link>
                );
            })}
        </nav>
    );
}
