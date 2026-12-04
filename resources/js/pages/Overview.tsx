import { Form, Head, usePage } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import type { SharedProps } from '@/types';

// Placeholder until the app shell and the real Overview land (docs/PLAN.md Phase 1 and 5)...
export default function Overview() {
    const { user } = usePage<SharedProps>().props;

    return (
        <>
            <Head title="Overview" />
            <main className="mx-auto flex max-w-[1160px] flex-col gap-4 px-8 py-7">
                <h1 className="text-[22px] leading-7 font-semibold tracking-[-0.01em]">Overview</h1>
                <p className="text-muted-foreground">
                    Signed in as <span className="font-mono text-foreground">{user?.email}</span>.
                </p>
                <Form action="/logout" method="post">
                    <Button type="submit" variant="outline">
                        Sign out
                    </Button>
                </Form>
            </main>
        </>
    );
}
