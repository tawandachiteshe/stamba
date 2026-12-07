import { Head, Link, router, usePage } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import AppLayout from '@/layouts/AppLayout';
import type { SharedProps } from '@/types';

/** From `src/http/error_page.rs` for failures; 4xx errors carry only `status` and `message`. */
interface Failure {
    status: number;
    message: string;
    kind?: 'database' | 'file_refused' | 'file_missing' | 'unknown';
    cause?: string;
    fix?: string;
    detail?: string | null;
    requestId?: string | null;
}

const CLIENT: Record<number, { title: string; fix: string }> = {
    404: { title: 'Page not found', fix: 'Check the address, or start again from Overview.' },
    419: { title: 'This page expired', fix: 'Reload the page and try again. Nothing was saved.' },
    429: { title: 'Too many requests', fix: 'Wait a minute, then try again.' },
};

function Explanation({ error, admin, requestId }: { error: Failure; admin: boolean; requestId: string | null }) {
    if (error.status < 500) {
        const known = CLIENT[error.status];
        return (
            <div className="flex max-w-[620px] flex-col gap-3">
                <h1 className="text-[22px] leading-7 font-semibold">
                    {known?.title ?? (error.status === 403 ? "You can't open this" : error.message)}
                </h1>
                <p className="text-muted-foreground">
                    {error.status === 403 ? error.message : (known?.fix ?? `The server answered ${error.status}.`)}
                </p>
                <div>
                    <Button asChild variant="outline" size="sm">
                        <Link href="/">Go to Overview</Link>
                    </Button>
                </div>
            </div>
        );
    }

    const id = error.requestId ?? requestId;
    const fileProblem = error.kind === 'file_refused' || error.kind === 'file_missing';
    return (
        <div className="flex max-w-[620px] flex-col gap-3 rounded-lg border bg-card p-6">
            <h1 className="text-[17px] font-semibold">{error.message}</h1>
            {error.detail && (
                <pre className="rounded-md bg-muted px-3 py-2 font-mono text-[12.5px] whitespace-pre-wrap">
                    {error.detail}
                </pre>
            )}
            <p className="text-[13px] text-muted-foreground">
                {error.cause ?? 'The dashboard failed while answering.'}{' '}
                {error.fix ?? 'Try again. If it keeps failing, the request ID finds the error in the log.'}
            </p>
            <div className="flex flex-wrap gap-2">
                <Button size="sm" onClick={() => router.reload()}>
                    Try again
                </Button>
                {admin && fileProblem && (
                    <Button asChild size="sm" variant="outline">
                        <Link href="/settings/server">Open Settings › Server</Link>
                    </Button>
                )}
            </div>
            {id && (
                <p className="text-xs text-muted-foreground">
                    Request ID <span className="font-mono">{id}</span> at{' '}
                    {new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' })}
                </p>
            )}
        </div>
    );
}

export default function Error({ error }: { error: Failure }) {
    const { user, requestId } = usePage<SharedProps>().props;
    const title = CLIENT[error.status]?.title ?? (error.status >= 500 ? error.message : String(error.status));

    if (user) {
        return (
            <AppLayout title={title}>
                <Explanation error={error} admin={user.role === 'admin'} requestId={requestId} />
            </AppLayout>
        );
    }

    return (
        <>
            <Head title={title} />
            <div className="flex min-h-screen items-center justify-center px-6">
                <Explanation error={error} admin={false} requestId={requestId} />
            </div>
        </>
    );
}
