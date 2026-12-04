import AppLayout, { PageHeader } from '@/layouts/AppLayout';

export default function Overview() {
    return (
        <AppLayout title="Overview">
            <PageHeader title="Overview" />
            <div className="rounded-lg border bg-card p-6 text-muted-foreground">
                Queue size, domain health and recent failures appear here once mailboxes and logs are connected.
            </div>
        </AppLayout>
    );
}
