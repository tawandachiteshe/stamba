import { Head, usePage } from '@inertiajs/react';
import { type ReactNode, useEffect, useState } from 'react';
import { toast } from 'sonner';

import { AppSidebar } from '@/components/app-sidebar';
import { CommandPalette } from '@/components/command-palette';
import { Toaster } from '@/components/ui/sonner';
import { TooltipProvider } from '@/components/ui/tooltip';
import type { SharedProps } from '@/types';

interface Props {
    title: string;
    /** Forms use the narrower 920px column (HANDOFF §6). */
    width?: 'page' | 'form';
    children: ReactNode;
}

export default function AppLayout({ title, width = 'page', children }: Props) {
    const page = usePage<SharedProps>();
    const { user } = page.props;
    const [searchOpen, setSearchOpen] = useState(false);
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

    useEffect(() => {
        if (typeof flashedToast === 'string') {
            toast.success(flashedToast);
        }
    }, [flashedToast]);

    if (!user) {
        return null;
    }

    return (
        <TooltipProvider delayDuration={300}>
            <Head title={title} />
            <div className="flex min-h-screen flex-col min-[900px]:flex-row min-[900px]:items-start">
                <AppSidebar user={user} onSearch={() => setSearchOpen(true)} />
                <main className={'w-full min-w-0 px-8 py-7 ' + (width === 'form' ? 'max-w-[920px]' : 'max-w-[1160px]')}>
                    {children}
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
