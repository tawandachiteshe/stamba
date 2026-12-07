import { router, useForm } from '@inertiajs/react';
import { Check } from 'lucide-react';
import { useEffect, useState } from 'react';

import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
    Dialog,
    DialogClose,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { bytes } from '@/lib/bytes';
import { explain, getJson } from '@/lib/http';
import { cn } from '@/lib/utils';

export type ExportFormat = 'mbox' | 'maildir' | 'eml';

export interface ExportRow {
    id: number;
    address: string;
    format: ExportFormat;
    formatLabel: string;
    status: 'queued' | 'building' | 'ready' | 'failed' | 'downloaded' | 'expired';
    percent: number;
    step: string | null;
    fileName: string | null;
    bytes: number | null;
    sha256: string | null;
    contents: string | null;
    error: string | null;
    expiresAt: string | null;
    createdAt: string;
}

interface Folder {
    id: string;
    name: string;
    messages: number;
    bytes: number;
    picked: boolean;
}

interface ExportForm {
    problem: string | null;
    folders: Folder[];
    dav: boolean;
}

type Range = 'all' | 'last_year' | 'last_month';

const FORMATS: { id: ExportFormat; label: string; help: string }[] = [
    {
        id: 'mbox',
        label: 'mbox files in a .zip',
        help: 'One file per folder. Opens in Thunderbird (ImportExportTools NG) and Apple Mail.',
    },
    {
        id: 'maildir',
        label: 'Maildir as .tar.gz',
        help: 'An exact copy of the folders and flags. For moving to another mail server.',
    },
    {
        id: 'eml',
        label: '.eml files in a .zip',
        help: 'One file per message. Any mail app or a text editor can open them.',
    },
];

const RANGES: { id: Range; label: string }[] = [
    { id: 'all', label: 'All time' },
    { id: 'last_year', label: 'Last 12 months' },
    { id: 'last_month', label: 'Last 30 days' },
];

/** The newest export of `address` the dialog should show, if any. */
export function latestExport(exports: ExportRow[], address: string): ExportRow | undefined {
    return exports.find((e) => e.address === address);
}

/**
 * Export mail (Mailboxes.dc.html): pick a format and folders, then follow the build. The file is
 * built in the background, so the dialog can be closed and opened again to download it.
 */
export function ExportMail({
    address,
    latest,
    onClose,
}: {
    address: string | null;
    latest: ExportRow | undefined;
    onClose: () => void;
}) {
    return (
        <Dialog open={address !== null} onOpenChange={(open) => !open && onClose()}>
            {address && (
                <DialogContent className="sm:max-w-[560px]">
                    <DialogHeader>
                        <DialogTitle>Export mail</DialogTitle>
                        <DialogDescription className="font-mono">{address}</DialogDescription>
                    </DialogHeader>
                    {latest && (latest.status === 'queued' || latest.status === 'building') ? (
                        <Building row={latest} onClose={onClose} />
                    ) : latest?.status === 'ready' ? (
                        <Ready row={latest} onClose={onClose} />
                    ) : (
                        <Pick address={address} failed={latest?.status === 'failed' ? latest : undefined} />
                    )}
                </DialogContent>
            )}
        </Dialog>
    );
}

function Pick({ address, failed }: { address: string; failed: ExportRow | undefined }) {
    const [loaded, setLoaded] = useState<ExportForm | { error: string } | null>(null);
    const form = useForm({
        format: 'mbox' as ExportFormat,
        folders: [] as string[],
        range: 'all' as Range,
        calendars: true,
        contacts: true,
    });

    useEffect(() => {
        let current = true;
        getJson<ExportForm>(`/mailboxes/${address}/exports/create`)
            .then((answer) => {
                if (!current) return;
                setLoaded(answer);
                form.setData(
                    'folders',
                    answer.folders.filter((f) => f.picked).map((f) => f.id),
                );
                form.setData('calendars', answer.dav);
                form.setData('contacts', answer.dav);
            })
            .catch(
                (error: unknown) =>
                    current &&
                    setLoaded({
                        error: explain(error, "The mailbox's folders couldn't be read. Try again in a moment."),
                    }),
            );
        return () => {
            current = false;
        };
        // Once per mailbox.
    }, [address]);

    if (loaded === null) {
        return <p className="text-[13px] text-muted-foreground">Reading the mailbox's folders…</p>;
    }
    if ('error' in loaded || loaded.problem) {
        return (
            <>
                <p className="text-[13px]">{'error' in loaded ? loaded.error : loaded.problem}</p>
                <DialogFooter>
                    <DialogClose asChild>
                        <Button type="button" variant="outline">
                            Close
                        </Button>
                    </DialogClose>
                </DialogFooter>
            </>
        );
    }

    const picked = loaded.folders.filter((f) => form.data.folders.includes(f.id));
    const total = picked.reduce((sum, f) => sum + f.bytes, 0);
    const toggle = (id: string, on: boolean) =>
        form.setData('folders', on ? [...form.data.folders, id] : form.data.folders.filter((f) => f !== id));

    return (
        <form
            className="flex flex-col gap-5"
            onSubmit={(event) => {
                event.preventDefault();
                form.post(`/mailboxes/${address}/exports`, { preserveScroll: true });
            }}
        >
            {failed?.error && (
                <p role="alert" className="rounded-md bg-danger-bg px-3 py-2 text-[13px] text-danger">
                    The last export failed: {failed.error}
                </p>
            )}
            <fieldset className="flex flex-col gap-2">
                <legend className="mb-2 text-[13px] font-medium">Format</legend>
                {FORMATS.map((f) => (
                    <label
                        key={f.id}
                        className={cn(
                            'flex cursor-pointer items-start gap-2.5 rounded-lg border px-3 py-2.5',
                            form.data.format === f.id ? 'border-foreground' : 'border-border',
                        )}
                    >
                        <input
                            type="radio"
                            name="format"
                            value={f.id}
                            checked={form.data.format === f.id}
                            onChange={() => form.setData('format', f.id)}
                            className="mt-1 accent-foreground"
                        />
                        <span className="flex flex-col gap-0.5">
                            <span className="text-[13px] font-medium">{f.label}</span>
                            <span className="text-xs text-muted-foreground">{f.help}</span>
                        </span>
                    </label>
                ))}
            </fieldset>

            <fieldset className="flex flex-col">
                <legend className="mb-2 text-[13px] font-medium">Folders</legend>
                {loaded.folders.length === 0 ? (
                    <p className="text-[13px] text-muted-foreground">No mail has been delivered to this mailbox yet.</p>
                ) : (
                    <ul className="max-h-[220px] overflow-y-auto rounded-lg border">
                        {loaded.folders.map((f) => (
                            <li key={f.id} className="border-b last:border-b-0">
                                <label className="flex cursor-pointer items-center gap-2.5 px-3 py-2 text-[13px]">
                                    <Checkbox
                                        checked={form.data.folders.includes(f.id)}
                                        onCheckedChange={(on) => toggle(f.id, on === true)}
                                    />
                                    <span className="flex-1">{f.name}</span>
                                    <span className="text-muted-foreground tabular-nums">
                                        {f.messages.toLocaleString()} {f.messages === 1 ? 'message' : 'messages'}
                                    </span>
                                    <span className="w-[64px] text-right text-muted-foreground tabular-nums">
                                        {bytes(f.bytes)}
                                    </span>
                                </label>
                            </li>
                        ))}
                    </ul>
                )}
                <FieldError message={form.errors.folders} />
            </fieldset>

            <div className="flex flex-wrap items-center gap-x-5 gap-y-3 text-[13px]">
                <label className="flex items-center gap-2">
                    <span className="font-medium">Date range</span>
                    <select
                        value={form.data.range}
                        onChange={(event) => form.setData('range', event.target.value as Range)}
                        className="h-[30px] rounded-md border border-input bg-card px-2 text-[13px]"
                    >
                        {RANGES.map((r) => (
                            <option key={r.id} value={r.id}>
                                {r.label}
                            </option>
                        ))}
                    </select>
                </label>
                {loaded.dav && (
                    <>
                        <label className="flex items-center gap-2">
                            <Checkbox
                                checked={form.data.calendars}
                                onCheckedChange={(on) => form.setData('calendars', on === true)}
                            />
                            Calendars (.ics)
                        </label>
                        <label className="flex items-center gap-2">
                            <Checkbox
                                checked={form.data.contacts}
                                onCheckedChange={(on) => form.setData('contacts', on === true)}
                            />
                            Contacts (.vcf)
                        </label>
                    </>
                )}
            </div>

            <p className="text-xs text-muted-foreground">
                {picked.length > 0 && <>About {bytes(total)} before compression. </>}
                It's built in the background, so you can close this and come back to download it. {address} is emailed
                that an export was made, and it's recorded in the audit log.
            </p>

            <DialogFooter>
                <DialogClose asChild>
                    <Button type="button" variant="outline">
                        Cancel
                    </Button>
                </DialogClose>
                <Button type="submit" disabled={form.processing || picked.length === 0}>
                    Start export
                </Button>
            </DialogFooter>
        </form>
    );
}

function Building({ row, onClose }: { row: ExportRow; onClose: () => void }) {
    const step = row.status === 'queued' ? 'Waiting for a worker' : (row.step ?? 'Starting');

    return (
        <>
            <div className="flex flex-col gap-2">
                <div className="flex justify-between text-[13px]">
                    <span>{step}…</span>
                    <span className="text-muted-foreground tabular-nums">{row.percent}%</span>
                </div>
                <div
                    role="progressbar"
                    aria-label="Export progress"
                    aria-valuenow={row.percent}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    className="h-2 overflow-hidden rounded bg-muted"
                >
                    <span
                        className="block h-2 bg-foreground transition-[width] duration-500 motion-reduce:transition-none"
                        style={{ width: `${row.percent}%` }}
                    />
                </div>
                <p className="text-xs text-muted-foreground">
                    The mailbox is read without changing it, and keeps working normally.
                </p>
            </div>
            <DialogFooter>
                <Button type="button" variant="outline" onClick={onClose}>
                    Run in background
                </Button>
            </DialogFooter>
        </>
    );
}

function Ready({ row, onClose }: { row: ExportRow; onClose: () => void }) {
    return (
        <>
            <div className="flex flex-col gap-2 text-[13px]">
                <span className="flex items-center gap-1.5 font-medium text-success">
                    <Check className="size-3.5" strokeWidth={3} aria-hidden />
                    Export ready
                </span>
                <span className="font-mono text-[12.5px] break-all">{row.fileName}</span>
                <span className="text-muted-foreground">
                    {row.bytes !== null && bytes(row.bytes)} with {row.contents}. The link works once and expires 24
                    hours after the export was built.
                </span>
                {row.sha256 && (
                    <span className="text-xs text-muted-foreground">
                        SHA-256 <span className="font-mono break-all">{row.sha256}</span>
                    </span>
                )}
            </div>
            <DialogFooter>
                <DialogClose asChild>
                    <Button type="button" variant="outline">
                        Close
                    </Button>
                </DialogClose>
                <Button asChild>
                    <a
                        href={`/exports/${row.id}/download`}
                        onClick={() => {
                            onClose();
                            // The download marks the export used; show that once it has started.
                            window.setTimeout(() => router.reload({ only: ['exports'] }), 2_000);
                        }}
                    >
                        Download
                    </a>
                </Button>
            </DialogFooter>
        </>
    );
}
