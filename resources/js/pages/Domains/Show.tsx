import { Link } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import AppLayout, { PageHeader } from '@/layouts/AppLayout';

interface Props {
    domain: { name: string; owners: string[]; quotaGb: number };
}

/** A placeholder until the domain page (DomainDetail.dc.html) lands in the next slice. */
export default function DomainShow({ domain }: Props) {
    return (
        <AppLayout title={domain.name}>
            <div className="flex flex-col gap-1.5">
                <Link href="/domains" className="text-[13px] text-muted-foreground hover:underline">
                    Domains
                </Link>
            </div>
            <PageHeader
                title={domain.name}
                description={domain.owners.length > 0 ? `Owned by ${domain.owners.join(', ')}` : 'No owner yet'}
                actions={
                    <Button variant="outline" asChild>
                        <Link href={`/domains/${domain.name}/records`}>DNS records</Link>
                    </Button>
                }
            />
            <div className="rounded-lg border bg-card p-6 text-muted-foreground">
                Checking the DNS records and the full domain page come next.
            </div>
        </AppLayout>
    );
}
