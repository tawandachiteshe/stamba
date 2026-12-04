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
                    <div className="flex gap-2">
                        <Button variant="outline" asChild>
                            <Link href={`/domains/${domain.name}/records`}>DNS records</Link>
                        </Button>
                        <Button variant="outline" asChild>
                            <Link href={`/domains/${domain.name}/verify`}>Check DNS</Link>
                        </Button>
                    </div>
                }
            />
            <div className="rounded-lg border bg-card p-6 text-muted-foreground">
                The full domain page (mailboxes, DKIM rotation) comes next.
            </div>
        </AppLayout>
    );
}
