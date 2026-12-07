import { Head, usePage } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef, useState } from 'react';

import { AppSidebar } from '@/components/app-sidebar';
import { CommandPalette } from '@/components/command-palette';
import { PageSkeleton, useSlowVisit } from '@/components/page-skeleton';
import { Toaster } from '@/components/ui/sonner';
import { TooltipProvider } from '@/components/ui/tooltip';
import { followJobs } from '@/lib/job-toasts';
import type { SharedProps } from '@/types';

interface Props {
    title: string;
    /** Forms use the narrower 920px column (HANDOFF §6). */
    width?: 'page' | 'form';
    children: ReactNode;
}

export default function AppLayout({ title, width = 'page', children }: Props) {
    const page = usePage<SharedProps>();
    const { user, pendingJobs } = page.props;
    const [searchOpen, setSearchOpen] = useState(false);
    const slow = useSlowVisit();
    const flashedToast = page.flash.toast;

    useEffect(() => {
        function onKeyDown(event: KeyboardEvent) {
            if (event.key.toLowerCase() === 'k' && (event.ctrlKey || event.metaKey)) {
                event.preventDefault();
                setSearchOpen((open) => !open);
            }
        }

        window.addEventListener('keydown', onKeyDown);

        return () => window.removeEventListener('keydown', onKeyDown);
    }, []);

    const pendingKey = (pendingJobs ?? []).join(',');
    const pendingRef = useRef<number[]>([]);
    pendingRef.current = pendingJobs ?? [];

    // A flashed message is shown once; if the same visit started mail-server changes, it follows them.
    useEffect(() => {
        if (typeof flashedToast === 'string') {
            followJobs(pendingRef.current, flashedToast);
        }
    }, [flashedToast]);

    // Changes still running when a page loads without a message, such as after a reload.
    useEffect(() => {
        followJobs(pendingKey === '' ? [] : pendingKey.split(',').map(Number), null);
    }, [pendingKey]);

    if (!user) {
        return null;
    }

    return (
        <TooltipProvider delayDuration={300}>
            <Head title={title} />
            <div className="flex min-h-screen flex-col min-[900px]:flex-row min-[900px]:items-start">
                <AppSidebar user={user} onSearch={() => setSearchOpen(true)} />
                <main className={'w-full min-w-0 px-8 py-7 ' + (width === 'form' ? 'max-w-[920px]' : 'max-w-[1160px]')}>
                    {slow && <PageSkeleton />}
                    {/* Kept mounted while loading, so a cancelled visit returns to the page as it was. */}
                    <div hidden={slow}>{children}</div>
                </main>
            </div>
            <CommandPalette user={user} open={searchOpen} onOpenChange={setSearchOpen} />
            <Toaster position="bottom-right" />
        </TooltipProvider>
    );
}

export function PageHeader({
    title,
    description,
    actions,
}: {
    title: string;
    description?: ReactNode;
    actions?: ReactNode;
}) {
    return (
        <div className="mb-6 flex flex-wrap items-start justify-between gap-4">
            <div className="flex flex-col gap-1">
                <h1 className="text-[22px] leading-7 font-semibold tracking-[-0.01em]">{title}</h1>
                {description && <p className="text-[13px] text-muted-foreground">{description}</p>}
            </div>
            {actions && <div className="flex gap-2">{actions}</div>}
        </div>
    );
}
