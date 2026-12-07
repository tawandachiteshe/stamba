import { router } from '@inertiajs/react';
import { toast } from 'sonner';

import { getJson } from '@/lib/http';

interface RunState {
    id: number;
    status: 'queued' | 'applying' | 'done' | 'failed';
    title: string;
    detail: string | null;
}

const POLL_MS = 1_500;
/** Longer than any change takes; past it the mail-server worker isn't running. */
const GIVE_UP_MS = 90_000;

/** Runs already shown in a toast, across page visits (the layout remounts on each). */
const followed = new Set<number>();

/**
 * Shows the server's flashed message, and if this visit started mail-server changes, keeps it
 * as a loading toast that turns into the result when they end (States.dc.html).
 */
export function followJobs(pending: number[], flashed: string | null) {
    const fresh = pending.filter((id) => !followed.has(id));
    if (fresh.length === 0) {
        if (flashed) {
            toast.success(flashed);
        }
        return;
    }
    fresh.forEach((id) => followed.add(id));

    const toastId = `jobs-${fresh[0]}`;
    toast.loading(flashed ?? 'Applying your change to the mail server', {
        id: toastId,
        description: 'The mail server reloads in a few seconds.',
    });
    void watch(fresh, toastId);
}

async function watch(ids: number[], toastId: string) {
    const startedAt = Date.now();
    let states: RunState[] = [];

    while (Date.now() - startedAt < GIVE_UP_MS) {
        await new Promise((resolve) => setTimeout(resolve, POLL_MS));
        try {
            states = await Promise.all(ids.map((id) => getJson<RunState>(`/job-runs/${id}`)));
        } catch {
            continue;
        }
        if (states.every((run) => run.status === 'done' || run.status === 'failed')) {
            const failed = states.find((run) => run.status === 'failed');
            if (failed) {
                toast.error(failed.title, { id: toastId, description: failed.detail, duration: 15_000 });
            } else {
                const last = states[states.length - 1];
                toast.success(last.title, { id: toastId, description: last.detail });
            }
            router.reload();
            return;
        }
    }

    toast.warning('Still waiting for the mail server', {
        id: toastId,
        description: 'The change is saved but no worker has picked it up. An admin can check Settings › Server.',
        duration: Infinity,
    });
}
