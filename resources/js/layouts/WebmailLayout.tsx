import { Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

export interface Folder {
    /** The mail server's name for it. */
    id: string;
    name: string;
    kind: 'inbox' | 'drafts' | 'sent' | 'archive' | 'junk' | 'trash' | 'other';
    unread: number;
}

export interface Person {
    name: string | null;
    address: string;
}

export function folderUrl(folder: string, page = 1): string {
    const query = new URLSearchParams({ folder });
    if (page > 1) {
        query.set('page', String(page));
    }
    return `/?${query}`;
}

export type Start = 'reply' | 'reply_all' | 'forward' | 'draft';

export function composeUrl(start: Start, folder: string, uid: number): string {
    return `/compose?${new URLSearchParams({ start, folder, uid: String(uid) })}`;
}

interface Props {
    title: string;
    mailbox: string;
    folders: Folder[];
    folder: string;
    /** What just happened, such as "Message sent." */
    status?: string | null;
    children: ReactNode;
}

export default function WebmailLayout({ title, mailbox, folders, folder, status, children }: Props) {
    const { name } = usePage<{ name: string }>().props;

    return (
        <>
            <Head title={title} />
            <div className="flex min-h-screen flex-col md:flex-row md:items-start">
                <aside className="flex shrink-0 flex-col border-b bg-sidebar md:sticky md:top-0 md:h-screen md:w-[220px] md:border-r md:border-b-0">
                    <div className="flex items-center justify-between gap-3 px-4 pt-4 pb-2 md:block">
                        <p className="text-[13px] font-semibold">{name} mail</p>
                        <p className="truncate font-mono text-xs text-muted-foreground md:mt-0.5" title={mailbox}>
                            {mailbox}
                        </p>
                    </div>
                    <div className="px-2 pt-1 md:pt-2">
                        <Button asChild size="sm" className="w-full">
                            <Link href="/compose">Write</Link>
                        </Button>
                    </div>
                    <nav
                        aria-label="Folders"
                        className="flex gap-0.5 overflow-x-auto px-2 py-2 md:flex-1 md:flex-col md:overflow-y-auto"
                    >
                        {folders.map((f) => (
                            <Link
                                key={f.id}
                                href={folderUrl(f.id)}
                                aria-current={f.id === folder ? 'page' : undefined}
                                className={cn(
                                    'flex shrink-0 items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-[13.5px] hover:bg-sidebar-accent',
                                    f.id === folder && 'bg-sidebar-accent font-medium',
                                )}
                            >
                                <span className="truncate">{f.name}</span>
                                {f.unread > 0 && (
                                    <span className="text-xs tabular-nums" aria-label={`${f.unread} unread`}>
                                        {f.unread}
                                    </span>
                                )}
                            </Link>
                        ))}
                        <Link
                            href="/logout"
                            method="post"
                            as="button"
                            className="shrink-0 rounded-md px-2.5 py-1.5 text-left text-[13px] text-muted-foreground hover:bg-sidebar-accent hover:text-foreground md:mt-auto"
                        >
                            Sign out
                        </Link>
                    </nav>
                </aside>
                <main className="w-full min-w-0 flex-1">
                    {status && (
                        <p role="status" className="border-b bg-secondary px-4 py-2 text-[13px] md:px-6">
                            {status}
                        </p>
                    )}
                    {children}
                </main>
            </div>
        </>
    );
}
