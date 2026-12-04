import { Head, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import type { SharedProps } from '@/types';

interface Props {
    title: string;
    footer?: ReactNode;
    children: ReactNode;
}

export default function AuthLayout({ title, footer, children }: Props) {
    const { name } = usePage<SharedProps>().props;

    return (
        <>
            <Head title={title} />
            <div className="flex min-h-screen justify-center px-6 pt-24 pb-12">
                <div className="flex w-[400px] max-w-full flex-col gap-6">
                    <div className="flex items-center gap-2.5">
                        <div className="flex size-7 items-center justify-center rounded-[6px] bg-foreground font-mono text-sm font-semibold text-background">
                            {name.charAt(0).toLowerCase()}
                        </div>
                        <span className="font-semibold">{name}</span>
                    </div>
                    <div className="flex flex-col gap-4 rounded-lg border bg-card p-6">{children}</div>
                    {footer && <p className="text-center text-xs text-muted-foreground">{footer}</p>}
                </div>
            </div>
        </>
    );
}

export function CardHeading({ title, description }: { title: string; description: ReactNode }) {
    return (
        <div className="flex flex-col gap-1">
            <h1 className="text-xl font-semibold">{title}</h1>
            <p className="text-[13px] text-muted-foreground">{description}</p>
        </div>
    );
}

export function FieldError({ message }: { message?: string }) {
    if (!message) {
        return null;
    }

    return (
        <p role="alert" className="text-[13px] text-danger">
            {message}
        </p>
    );
}
