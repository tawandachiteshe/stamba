import { Head } from '@inertiajs/react';

interface Props {
    error: {
        status: number;
        message: string;
    };
}

export default function Error({ error }: Props) {
    return (
        <>
            <Head title={String(error.status)} />
            <div className="flex min-h-screen items-center justify-center px-6">
                <main className="flex items-center gap-4 text-muted-foreground">
                    <span className="border-r pr-4 font-mono text-lg font-medium text-foreground">{error.status}</span>
                    <p>{error.message}</p>
                </main>
            </div>
        </>
    );
}
