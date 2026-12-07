import { Link } from '@inertiajs/react';
import { type ExportRow } from '@/components/export-mail';
import { SettingsTabs } from '@/components/settings-tabs';
import { StatusMark, type Tone } from '@/components/status-pill';
import { Button } from '@/components/ui/button';
import { EmptyState } from '@/components/empty-state';
import AppLayout, { PageHeader } from '@/layouts/AppLayout';
import { bytes } from '@/lib/bytes';

type Row = ExportRow & { by: string | null };

const STATUS: Record<ExportRow['status'], { tone: Tone; label: string }> = {
    queued: { tone: 'warn', label: 'Waiting' },
    building: { tone: 'warn', label: 'Building' },
    ready: { tone: 'ok', label: 'Ready' },
    failed: { tone: 'bad', label: 'Failed' },
    downloaded: { tone: 'neutral', label: 'Downloaded' },
    expired: { tone: 'neutral', label: 'Expired' },
};

function started(iso: string): string {
    const at = new Date(iso);
    const clock = at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    return at.toDateString() === new Date().toDateString()
        ? `Today ${clock}`
        : `${at.toLocaleDateString([], { day: 'numeric', month: 'short' })}, ${clock}`;
}

export default function Exports({ exports }: { exports: Row[] }) {
    return (
        <AppLayout title="Settings">
            <PageHeader title="Settings" />
            <SettingsTabs />
            <p className="mb-4 max-w-[620px] text-[13px] text-muted-foreground">
                Mail exports from the last 7 days. Download links work once and expire after 24 hours; the file is then
                deleted. Start an export from a mailbox's menu on the Mailboxes page.
            </p>
            {exports.length === 0 ? (
                <EmptyState
                    title="No exports in the last 7 days"
                    action={
                        <Button asChild variant="outline">
                            <Link href="/mailboxes">Go to Mailboxes</Link>
                        </Button>
                    }
                >
                    Exports anyone starts show up here while their file can still be downloaded.
                </EmptyState>
            ) : (
                <div className="overflow-x-auto rounded-lg border bg-card">
                    <table className="w-full border-collapse text-left">
                        <thead className="text-xs text-muted-foreground">
                            <tr className="border-b">
                                <th className="h-9 px-3 font-medium">Mailbox</th>
                                <th className="h-9 px-3 font-medium">Format</th>
                                <th className="h-9 px-3 font-medium">Made by</th>
                                <th className="h-9 px-3 font-medium">Started</th>
                                <th className="h-9 px-3 font-medium">Size</th>
                                <th className="h-9 px-3 font-medium">Status</th>
                                <th className="h-9 px-3">
                                    <span className="sr-only">Actions</span>
                                </th>
                            </tr>
                        </thead>
                        <tbody>
                            {exports.map((e) => (
                                <tr key={e.id} className="border-b align-middle last:border-b-0">
                                    <td className="h-[46px] px-3 font-mono text-[13px]">{e.address}</td>
                                    <td className="px-3 text-[13px]">{e.formatLabel}</td>
                                    <td className="px-3 text-[13px]">
                                        {e.by ?? <span className="text-muted-foreground">Removed person</span>}
                                    </td>
                                    <td className="px-3 text-[13px]">{started(e.createdAt)}</td>
                                    <td className="px-3 text-[13px] tabular-nums">
                                        {e.bytes === null ? '—' : bytes(e.bytes)}
                                    </td>
                                    <td className="px-3">
                                        <span title={e.error ?? undefined}>
                                            <StatusMark tone={STATUS[e.status].tone}>
                                                {STATUS[e.status].label}
                                                {e.status === 'building' && ` ${e.percent}%`}
                                            </StatusMark>
                                        </span>
                                        {e.status === 'failed' && e.error && (
                                            <div className="max-w-[320px] text-xs whitespace-normal text-muted-foreground">
                                                {e.error}
                                            </div>
                                        )}
                                    </td>
                                    <td className="px-3 text-right">
                                        {e.status === 'ready' && (
                                            <Button asChild size="sm" variant="outline">
                                                <a href={`/exports/${e.id}/download`}>Download</a>
                                            </Button>
                                        )}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}
        </AppLayout>
    );
}
