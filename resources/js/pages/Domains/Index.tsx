import { Link, router } from '@inertiajs/react';
import { Plus, RefreshCw, Search } from 'lucide-react';
import { useState } from 'react';

import { StatusPill } from '@/components/status-pill';
import { Button } from '@/components/ui/button';
import { EmptyState, NoMatchRow } from '@/components/empty-state';
import AppLayout, { PageHeader } from '@/layouts/AppLayout';
import { ago } from '@/lib/time';

interface DomainRow {
    name: string;
    owners: string[];
    quotaGb: number;
    dns: { found: number; total: number; requiredOk: boolean; checkedAt: string } | null;
}

function DnsStatus({ dns }: { dns: DomainRow['dns'] }) {
    if (dns === null) {
        return <span className="text-[13px] text-muted-foreground">Not checked yet</span>;
    }
    const toFix = dns.total - dns.found;
    if (!dns.requiredOk) {
        return <StatusPill tone="bad">Mail can't flow yet</StatusPill>;
    }

    return toFix === 0 ? (
        <StatusPill tone="ok">All {dns.total} found</StatusPill>
    ) : (
        <StatusPill tone="warn">{toFix} to fix</StatusPill>
    );
}

interface Props {
    domains: DomainRow[];
    canCreate: boolean;
}

export default function DomainsIndex({ domains, canCreate }: Props) {
    const [filter, setFilter] = useState('');
    const needle = filter.trim().toLowerCase();
    const shown = needle
        ? domains.filter((d) => d.name.includes(needle) || d.owners.some((o) => o.toLowerCase().includes(needle)))
        : domains;

    return (
        <AppLayout title="Domains">
            <PageHeader
                title="Domains"
                description={`${domains.length} ${domains.length === 1 ? 'domain' : 'domains'}. DNS is checked every 15 minutes.`}
                actions={
                    canCreate && (
                        <div className="flex gap-2">
                            {domains.length > 0 && (
                                <Button
                                    variant="outline"
                                    onClick={() => router.post('/dns-rechecks', {}, { preserveScroll: true })}
                                >
                                    <RefreshCw aria-hidden />
                                    Recheck all
                                </Button>
                            )}
                            <Button asChild>
                                <Link href="/domains/new">
                                    <Plus aria-hidden />
                                    Add domain
                                </Link>
                            </Button>
                        </div>
                    )
                }
            />
            {domains.length === 0 ? (
                <EmptyState
                    title="No domains yet"
                    action={
                        canCreate && (
                            <Button asChild>
                                <Link href="/domains/new">
                                    <Plus aria-hidden />
                                    Add domain
                                </Link>
                            </Button>
                        )
                    }
                >
                    {canCreate
                        ? "Add the first one to create mailboxes. You'll need to be able to change its DNS records, at Cloudflare or wherever it's hosted."
                        : 'An admin assigns domains to you. Ask them to add yours.'}
                </EmptyState>
            ) : (
                <div className="flex flex-col gap-3">
                    <label className="flex h-[34px] w-[260px] items-center gap-2 rounded-md border bg-card px-2.5 text-muted-foreground">
                        <Search className="size-3.5" aria-hidden />
                        <span className="sr-only">Filter domains</span>
                        <input
                            type="search"
                            value={filter}
                            onChange={(event) => setFilter(event.target.value)}
                            placeholder="Filter by domain or owner"
                            className="w-full bg-transparent text-foreground outline-none"
                        />
                    </label>
                    <div className="overflow-x-auto rounded-lg border bg-card">
                        <table className="w-full border-collapse">
                            <thead>
                                <tr className="text-left text-xs font-medium text-muted-foreground">
                                    <th className="h-9 border-b px-3 font-medium">Domain</th>
                                    <th className="h-9 border-b px-3 font-medium">DNS</th>
                                    <th className="h-9 border-b px-3 font-medium">Checked</th>
                                    <th className="h-9 border-b px-3 font-medium">Storage</th>
                                </tr>
                            </thead>
                            <tbody>
                                {shown.map((domain) => (
                                    <tr key={domain.name} className="border-b last:border-b-0 hover:bg-muted">
                                        <td className="h-[52px] px-3">
                                            <div className="flex flex-col">
                                                <Link
                                                    href={`/domains/${domain.name}`}
                                                    className="font-mono text-[13.5px] font-medium hover:underline"
                                                >
                                                    {domain.name}
                                                </Link>
                                                <span className="text-xs text-muted-foreground">
                                                    {domain.owners.length > 0
                                                        ? domain.owners.join(', ')
                                                        : 'No owner yet'}
                                                </span>
                                            </div>
                                        </td>
                                        <td className="px-3">
                                            <DnsStatus dns={domain.dns} />
                                        </td>
                                        <td className="px-3 text-[13px] text-muted-foreground">
                                            {domain.dns ? ago(domain.dns.checkedAt) : 'Never'}
                                        </td>
                                        <td className="px-3 font-mono text-xs text-muted-foreground">
                                            {domain.quotaGb} GB
                                        </td>
                                    </tr>
                                ))}
                                {shown.length === 0 && (
                                    <NoMatchRow
                                        columns={4}
                                        title={`No domain or owner matches “${filter}”`}
                                        onClear={() => setFilter('')}
                                    />
                                )}
                            </tbody>
                        </table>
                    </div>
                </div>
            )}
        </AppLayout>
    );
}
