import type { Tone } from '@/components/status-pill';

export type DeliveryState = 'delivered' | 'deferred' | 'bounced' | 'expired' | 'rejected' | 'queued';

export const DELIVERY: Record<DeliveryState, { label: string; tone: Tone }> = {
    delivered: { label: 'Delivered', tone: 'ok' },
    deferred: { label: 'Deferred', tone: 'warn' },
    bounced: { label: 'Bounced', tone: 'bad' },
    expired: { label: 'Gave up', tone: 'bad' },
    rejected: { label: 'Rejected', tone: 'bad' },
    queued: { label: 'In queue', tone: 'neutral' },
};
