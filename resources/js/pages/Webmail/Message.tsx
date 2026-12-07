import { Link } from '@inertiajs/react';
import { Paperclip } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';
import WebmailLayout, { composeUrl, type Folder, folderUrl, type Person } from '@/layouts/WebmailLayout';
import { bytes } from '@/lib/bytes';

interface Opened {
    subject: string | null;
    from: Person[];
    to: Person[];
    cc: Person[];
    at: string | null;
    /** Set when there is no HTML. */
    text: string | null;
    remotePictures: boolean;
    attachments: { index: number; name: string; size: number }[];
}

interface Props {
    mailbox: string;
    folders: Folder[];
    folder: string;
    page: number;
    uid: number;
    message: Opened;
}

function People({ label, people }: { label: string; people: Person[] }) {
    if (people.length === 0) {
        return null;
    }
    return (
        <div className="flex gap-2">
            <dt className="w-10 shrink-0 text-muted-foreground">{label}</dt>
            <dd className="min-w-0 break-words">
                {people.map((p, i) => (
                    <span key={`${p.address}-${i}`}>
                        {i > 0 && ', '}
                        {/* The address always shows: anyone can write any name next to it. */}
                        {p.name ? (
                            <>
                                {p.name} <span className="text-muted-foreground">&lt;{p.address}&gt;</span>
                            </>
                        ) : (
                            p.address
                        )}
                    </span>
                ))}
            </dd>
        </div>
    );
}

/** The email's own HTML. The frame runs no scripts; it only grows to fit what is in it. */
function HtmlBody({ src }: { src: string }) {
    const frame = useRef<HTMLIFrameElement>(null);
    const observer = useRef<ResizeObserver | null>(null);
    const [height, setHeight] = useState(240);

    useEffect(() => () => observer.current?.disconnect(), []);

    function fit() {
        const body = frame.current?.contentDocument?.body;
        if (!body) {
            return;
        }
        observer.current?.disconnect();
        observer.current = new ResizeObserver(() => setHeight(body.scrollHeight));
        observer.current.observe(body);
    }

    return (
        <iframe
            ref={frame}
            src={src}
            title="Message"
            sandbox="allow-same-origin allow-popups allow-popups-to-escape-sandbox"
            referrerPolicy="no-referrer"
            onLoad={fit}
            style={{ height }}
            className="w-full rounded-md border bg-white"
        />
    );
}

export default function Message({ mailbox, folders, folder, page, uid, message }: Props) {
    const [pictures, setPictures] = useState(false);
    const back = folders.find((f) => f.id === folder)?.name ?? folder;
    const subject = message.subject || 'No subject';
    const inFolder = new URLSearchParams({ folder });

    return (
        <WebmailLayout title={subject} mailbox={mailbox} folders={folders} folder={folder}>
            <article className="flex max-w-[900px] flex-col gap-4 px-4 py-4 md:px-6">
                <Link
                    href={folderUrl(folder, page)}
                    className="self-start text-[13px] text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
                >
                    Back to {back}
                </Link>
                <h1 className="text-xl leading-7 font-semibold break-words">{subject}</h1>
                <dl className="flex flex-col gap-1 text-[13.5px]">
                    <People label="From" people={message.from} />
                    <People label="To" people={message.to} />
                    <People label="Cc" people={message.cc} />
                    {message.at && (
                        <div className="flex gap-2">
                            <dt className="w-10 shrink-0 text-muted-foreground">Sent</dt>
                            <dd>
                                {new Date(message.at).toLocaleString([], { dateStyle: 'full', timeStyle: 'short' })}
                            </dd>
                        </div>
                    )}
                </dl>
                <div className="flex flex-wrap gap-2">
                    <Button asChild size="sm" variant="outline">
                        <Link href={composeUrl('reply', folder, uid)}>Reply</Link>
                    </Button>
                    {message.to.length + message.cc.length > 1 && (
                        <Button asChild size="sm" variant="outline">
                            <Link href={composeUrl('reply_all', folder, uid)}>Reply to all</Link>
                        </Button>
                    )}
                    <Button asChild size="sm" variant="outline">
                        <Link href={composeUrl('forward', folder, uid)}>Forward</Link>
                    </Button>
                </div>
                {message.attachments.length > 0 && (
                    <ul className="flex flex-wrap gap-2" aria-label="Attachments">
                        {message.attachments.map((a) => (
                            <li key={a.index} className="max-w-full">
                                <a
                                    href={`/messages/${uid}/attachments/${a.index}?${inFolder}`}
                                    download
                                    className="flex items-center gap-2 rounded-md border bg-card px-3 py-2 text-[13px] hover:bg-secondary"
                                >
                                    <Paperclip className="size-3.5 shrink-0" aria-hidden />
                                    <span className="truncate">{a.name}</span>
                                    <span className="shrink-0 text-muted-foreground">{bytes(a.size)}</span>
                                </a>
                            </li>
                        ))}
                    </ul>
                )}
                {message.remotePictures && !pictures && (
                    <div className="flex flex-wrap items-center justify-between gap-3 rounded-md bg-secondary px-3 py-2 text-[13px]">
                        <p>Pictures are hidden. Loading them can tell the sender you opened this.</p>
                        <Button size="sm" variant="outline" onClick={() => setPictures(true)}>
                            Show pictures
                        </Button>
                    </div>
                )}
                {message.text === null ? (
                    <HtmlBody src={`/messages/${uid}/body?${inFolder}${pictures ? '&pictures=true' : ''}`} />
                ) : (
                    <div className="max-w-[75ch] text-sm leading-6 break-words whitespace-pre-wrap">{message.text}</div>
                )}
            </article>
        </WebmailLayout>
    );
}
