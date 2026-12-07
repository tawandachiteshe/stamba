import { SettingsTabs } from '@/components/settings-tabs';
import { StatusMark, type Tone } from '@/components/status-pill';
import AppLayout, { PageHeader } from '@/layouts/AppLayout';

interface Check {
    label: string;
    value: string;
    tone: 'ok' | 'warn' | 'bad' | null;
    status: string | null;
    fix: string | null;
}

export default function Server({ checks }: { checks: Check[] }) {
    return (
        <AppLayout title="Settings">
            <PageHeader title="Settings" />
            <SettingsTabs />
            <p className="mb-4 max-w-[620px] text-[13px] text-muted-foreground">
                What this dashboard is connected to, checked when you opened this page.
            </p>
            <div className="max-w-[960px] overflow-x-auto rounded-lg border bg-card">
                <table className="w-full border-collapse text-left">
                    <tbody>
                        {checks.map((c) => (
                            <tr key={c.label} className="border-b align-top last:border-b-0">
                                <th scope="row" className="w-[220px] px-3 py-3 text-[13px] font-medium">
                                    {c.label}
                                </th>
                                <td className="px-3 py-3 text-[13px]">
                                    <span className="font-mono text-[12.5px] break-all">{c.value}</span>
                                    {c.fix && <p className="mt-1 text-xs text-muted-foreground">{c.fix}</p>}
                                </td>
                                <td className="w-[160px] px-3 py-3 text-right">
                                    {c.tone && c.status && <StatusMark tone={c.tone as Tone}>{c.status}</StatusMark>}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>
        </AppLayout>
    );
}
