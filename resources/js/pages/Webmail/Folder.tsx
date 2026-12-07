import { Link, router, usePage } from '@inertiajs/react';
import { Paperclip, Reply } from 'lucide-react';

import { Button } from '@/components/ui/button';
import WebmailLayout, { composeUrl, type Folder as MailFolder, folderUrl, type Person } from '@/layouts/WebmailLayout';
import { cn } from '@/lib/utils';

interface Summary {
    uid: number;
    from: Person[];
    to: Person[];
    subject: string | null;
    at: string | null;
    unread: boolean;
    answered: boolean;
    attachments: boolean;
}

interface Props {
    mailbox: string;
    folders: MailFolder[];
    folder: string;
    messages: Summary[];
    total: number;
    page: number;
    perPage: number;
}

/** "14:05" today, "4 Dec" this year, "4 Dec 2025" before that. */
function when(iso: string): string {
    const at = new Date(iso);
    const now = new Date();
    if (at.toDateString() === now.toDateString()) {
        return at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    }
    return at.toLocaleDateString([], {
        day: 'numeric',
        month: 'short',
        year: at.getFullYear() === now.getFullYear() ? undefined : 'numeric',
    });
}

function names(people: Person[]): string {
    return people.map((p) => p.name ?? p.address).join(', ');
}

export default function Folder({ mailbox, folders, folder, messages, total, page, perPage }: Props) {
    const status = usePage<{ status: string | null }>().props.status;
    const current = folders.find((f) => f.id === folder);
    const title = current?.name ?? folder;
    // In folders of your own mail, who it went to says more than who sent it.
    const outgoing = current?.kind === 'sent' || current?.kind === 'drafts';
    const first = (page - 1) * perPage + 1;
    const last = Math.min(page * perPage, total);

    return (
        <WebmailLayout title={title} mailbox={mailbox} folders={folders} folder={folder} status={status}>
            <header className="flex min-h-14 flex-wrap items-center justify-between gap-3 border-b px-4 py-2.5 md:px-6">
                <h1 className="text-[17px] font-semibold">{title}</h1>
                <div className="flex items-center gap-2">
                    {total > perPage && (
                        <>
                            <span className="text-[13px] text-muted-foreground tabular-nums">
                                {first} to {last} of {total}
                            </span>
                            <Button
                                size="sm"
                                variant="outline"
                                disabled={page === 1}
                                onClick={() => router.visit(folderUrl(folder, page - 1))}
                            >
                                Newer
                            </Button>
                            <Button
                                size="sm"
                                variant="outline"
                                disabled={last >= total}
                                onClick={() => router.visit(folderUrl(folder, page + 1))}
                            >
                                Older
                            </Button>
                        </>
                    )}
                    <Button size="sm" variant="outline" onClick={() => router.reload()}>
                        Check for mail
                    </Button>
                </div>
            </header>
            {messages.length === 0 ? (
                <p className="px-4 py-10 text-muted-foreground md:px-6">
                    {total === 0 ? `Nothing in ${title}.` : 'No more messages.'}
                </p>
            ) : (
                <ul>
                    {messages.map((m) => {
                        const who = names(outgoing ? m.to : m.from);
                        return (
                            <li key={m.uid} className="border-b">
                                <Link
                                    href={
                                        current?.kind === 'drafts'
                                            ? composeUrl('draft', folder, m.uid)
                                            : `/messages/${m.uid}?${new URLSearchParams({ folder, page: String(page) })}`
                                    }
                                    className={cn(
                                        'grid grid-cols-[minmax(0,1fr)_auto] gap-x-4 gap-y-0.5 px-4 py-2.5 text-sm hover:bg-secondary md:grid-cols-[200px_minmax(0,1fr)_auto] md:px-6',
                                        m.unread ? 'bg-card font-semibold' : 'text-muted-foreground',
                                    )}
                                >
                                    <span className="truncate">
                                        {m.unread && <span className="sr-only">Unread. </span>}
                                        {who || (outgoing ? 'No recipient' : 'Unknown sender')}
                                    </span>
                                    <span className="order-last col-span-2 flex min-w-0 items-center gap-2 md:order-none md:col-span-1">
                                        {m.answered && <Reply className="size-3.5 shrink-0" aria-label="Replied" />}
                                        <span className={cn('truncate', !m.unread && 'text-foreground')}>
                                            {m.subject || 'No subject'}
                                        </span>
                                        {m.attachments && (
                                            <Paperclip className="size-3.5 shrink-0" aria-label="Has attachments" />
                                        )}
                                    </span>
                                    <span className="text-right text-[13px] whitespace-nowrap tabular-nums">
                                        {m.at && when(m.at)}
                                    </span>
                                </Link>
                            </li>
                        );
                    })}
                </ul>
            )}
        </WebmailLayout>
    );
}
