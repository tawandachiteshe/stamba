import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';

import { applyTheme } from '@/hooks/use-theme';

applyTheme();

void createInertiaApp({
    serverHead: true,
    progress: {
        color: '#17181A',
    },
});

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
