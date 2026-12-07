import { router, useForm, usePage } from '@inertiajs/react';
import { X } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';

import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import WebmailLayout, { type Folder } from '@/layouts/WebmailLayout';
import { bytes } from '@/lib/bytes';

type Start = 'new' | 'reply' | 'reply_all' | 'forward' | 'draft';

interface Props {
    mailbox: string;
    folders: Folder[];
    start: Start;
    source: { folder: string; uid: number } | null;
    letter: {
        to: string;
        cc: string;
        bcc: string;
        subject: string;
        text: string;
        attachments: { index: number; name: string; size: number }[];
    };
    maxFileBytes: number;
}

const TITLES: Record<Start, string> = {
    new: 'New message',
    reply: 'Reply',
    reply_all: 'Reply to all',
    forward: 'Forward',
    draft: 'Draft',
};

const LEAVE = 'Leave without sending? Anything since your last saved draft is lost.';

function Row({ label, htmlFor, children }: { label: string; htmlFor: string; children: ReactNode }) {
    return (
        <div className="grid gap-x-3 gap-y-1 sm:grid-cols-[64px_minmax(0,1fr)] sm:items-center">
            <label htmlFor={htmlFor} className="text-[13px] text-muted-foreground">
                {label}
            </label>
            {children}
        </div>
    );
}

function FileChip({ name, size, onRemove }: { name: string; size: number; onRemove: () => void }) {
    return (
        <li className="flex max-w-full items-center gap-2 rounded-md border bg-card py-1 pr-1 pl-3 text-[13px]">
            <span className="truncate">{name}</span>
            <span className="shrink-0 text-muted-foreground">{bytes(size)}</span>
            <button
                type="button"
                onClick={onRemove}
                aria-label={`Remove ${name}`}
                className="rounded p-1 hover:bg-secondary"
            >
                <X className="size-3.5" aria-hidden />
            </button>
        </li>
    );
}

function Composer({ start, source, letter, maxFileBytes }: Props) {
    const form = useForm({
        start,
        folder: source?.folder ?? '',
        uid: source?.uid ?? '',
        to: letter.to,
        cc: letter.cc,
        bcc: letter.bcc,
        subject: letter.subject,
        text: letter.text,
        keep: letter.attachments.map((a) => a.index),
        files: [] as File[],
    });
    const { data, setData, processing, isDirty } = form;
    // The server can answer for `send`, which isn't a field.
    const errors = form.errors as Record<string, string | undefined>;
    const [copies, setCopies] = useState(letter.cc !== '' || letter.bcc !== '');
    const picker = useRef<HTMLInputElement>(null);
    const leaving = useRef(false);
    const text = useRef<HTMLTextAreaElement>(null);

    const kept = letter.attachments.filter((a) => data.keep.includes(a.index));
    const total = [...kept, ...data.files].reduce((sum, f) => sum + f.size, 0);
    const tooBig = total > maxFileBytes;

    useEffect(() => {
        if (start === 'reply' || start === 'reply_all') {
            text.current?.focus();
            text.current?.setSelectionRange(0, 0);
        }
    }, [start]);

    useEffect(() => {
        if (!isDirty) {
            return;
        }
        const onUnload = (event: BeforeUnloadEvent) => event.preventDefault();
        window.addEventListener('beforeunload', onUnload);
        const stop = router.on('before', () => leaving.current || window.confirm(LEAVE));
        return () => {
            window.removeEventListener('beforeunload', onUnload);
            stop();
        };
    }, [isDirty]);

    function submit(url: string) {
        leaving.current = true;
        form.post(url, {
            forceFormData: true,
            onFinish: () => {
                leaving.current = false;
            },
        });
    }

    return (
        <form
            className="flex max-w-[900px] flex-col gap-3 px-4 py-4 md:px-6"
            onSubmit={(event) => {
                event.preventDefault();
                submit('/letters');
            }}
        >
            <h1 className="text-[17px] font-semibold">{TITLES[start]}</h1>
            <Row label="To" htmlFor="to">
                <div className="flex items-center gap-2">
                    <Input
                        id="to"
                        value={data.to}
                        onChange={(e) => setData('to', e.target.value)}
                        placeholder="name@example.com, another@example.com"
                        autoFocus={start === 'new' || start === 'forward'}
                        autoComplete="off"
                        aria-invalid={errors.to ? true : undefined}
                    />
                    {!copies && (
                        <Button type="button" size="sm" variant="ghost" onClick={() => setCopies(true)}>
                            Cc, Bcc
                        </Button>
                    )}
                </div>
            </Row>
            <FieldError message={errors.to} />
            {copies && (
                <>
                    <Row label="Cc" htmlFor="cc">
                        <Input
                            id="cc"
                            value={data.cc}
                            onChange={(e) => setData('cc', e.target.value)}
                            autoComplete="off"
                        />
                    </Row>
                    <FieldError message={errors.cc} />
                    <Row label="Bcc" htmlFor="bcc">
                        <Input
                            id="bcc"
                            value={data.bcc}
                            onChange={(e) => setData('bcc', e.target.value)}
                            autoComplete="off"
                        />
                    </Row>
                    <FieldError message={errors.bcc} />
                </>
            )}
            <Row label="Subject" htmlFor="subject">
                <Input id="subject" value={data.subject} onChange={(e) => setData('subject', e.target.value)} />
            </Row>
            <textarea
                ref={text}
                aria-label="Message"
                value={data.text}
                onChange={(e) => setData('text', e.target.value)}
                className="min-h-[340px] w-full resize-y rounded-md border border-input bg-card px-3 py-2.5 text-base leading-6 outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 md:text-sm md:leading-6"
            />
            {(kept.length > 0 || data.files.length > 0) && (
                <ul className="flex flex-wrap gap-2" aria-label="Attachments">
                    {kept.map((a) => (
                        <FileChip
                            key={`kept-${a.index}`}
                            name={a.name}
                            size={a.size}
                            onRemove={() =>
                                setData(
                                    'keep',
                                    data.keep.filter((i) => i !== a.index),
                                )
                            }
                        />
                    ))}
                    {data.files.map((file, at) => (
                        <FileChip
                            key={`${file.name}-${at}`}
                            name={file.name}
                            size={file.size}
                            onRemove={() =>
                                setData(
                                    'files',
                                    data.files.filter((_, i) => i !== at),
                                )
                            }
                        />
                    ))}
                </ul>
            )}
            <FieldError
                message={
                    tooBig
                        ? `These files come to ${bytes(total)}. One message can carry ${bytes(maxFileBytes)}.`
                        : (errors.files ?? errors.send)
                }
            />
            <div className="flex flex-wrap items-center gap-2">
                <Button type="submit" disabled={processing || tooBig}>
                    {processing ? 'Working' : 'Send'}
                </Button>
                <Button
                    type="button"
                    variant="outline"
                    disabled={processing || tooBig}
                    onClick={() => submit('/drafts')}
                >
                    Save draft
                </Button>
                <Button type="button" variant="outline" onClick={() => picker.current?.click()}>
                    Attach files
                </Button>
                <input
                    ref={picker}
                    type="file"
                    multiple
                    hidden
                    onChange={(e) => {
                        setData('files', [...data.files, ...Array.from(e.target.files ?? [])]);
                        e.target.value = '';
                    }}
                />
            </div>
        </form>
    );
}

export default function Compose(props: Props) {
    const status = usePage<{ status: string | null }>().props.status;
    const { mailbox, folders, start, source } = props;

    return (
        <WebmailLayout
            title={TITLES[start]}
            mailbox={mailbox}
            folders={folders}
            folder={start === 'draft' ? (source?.folder ?? '') : ''}
            status={status}
        >
            {/* A saved draft comes back as a new message on the server, so the form starts over from it. */}
            <Composer key={`${start}-${source?.folder}-${source?.uid}`} {...props} />
        </WebmailLayout>
    );
}
