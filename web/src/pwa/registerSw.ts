export interface OfflinePwaStatus {
  supported: boolean;
  isOnline: boolean;
  isStandalone: boolean;
  isIosSafari: boolean;
  swState: 'unsupported' | 'registering' | 'active' | 'error';
  wasmCached: boolean;
  cachedAssetCount: number;
  updateAvailable: boolean;
  swError: string | null;
}

export function detectStandalonePwa(): boolean {
  if (typeof window === 'undefined') return false;
  const nav = window.navigator as Navigator & { standalone?: boolean };
  return (
    nav.standalone === true ||
    window.matchMedia?.('(display-mode: standalone)')?.matches === true
  );
}

export function detectIosSafari(): boolean {
  if (typeof navigator === 'undefined') return false;
  const ua = navigator.userAgent || '';
  const isIosDevice =
    /iPad|iPhone|iPod/.test(ua) ||
    (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1);
  const isWebkit = /WebKit/i.test(ua) && !/CriOS|FxiOS|EdgiOS|OPiOS/.test(ua);
  return isIosDevice && isWebkit;
}

export async function inspectOfflineCacheStatus(): Promise<{
  wasmCached: boolean;
  cachedAssetCount: number;
}> {
  if (typeof caches === 'undefined' || typeof document === 'undefined') {
    return { wasmCached: false, cachedAssetCount: 0 };
  }
  try {
    const keys = await caches.keys();
    const relevant = keys.filter((k) => k.startsWith('tienlen-master-offline-'));
    let cachedAssetCount = 0;
    let wasmCached = false;
    const wasmHref = new URL('wasm/tienlen_wasm.wasm', document.baseURI).href;
    for (const key of relevant) {
      const cache = await caches.open(key);
      const reqs = await cache.keys();
      cachedAssetCount += reqs.length;
      if (await cache.match(wasmHref)) {
        wasmCached = true;
      }
    }
    return { wasmCached, cachedAssetCount };
  } catch {
    return { wasmCached: false, cachedAssetCount: 0 };
  }
}

export function subscribePwaLifecycle(
  onStatus: (status: OfflinePwaStatus) => void,
): { cleanup: () => void; applyUpdate: () => void } {
  const swSupported =
    typeof navigator !== 'undefined' && 'serviceWorker' in navigator;

  let current: OfflinePwaStatus = {
    supported: swSupported,
    isOnline: typeof navigator !== 'undefined' ? navigator.onLine : true,
    isStandalone: detectStandalonePwa(),
    isIosSafari: detectIosSafari(),
    swState: swSupported ? 'registering' : 'unsupported',
    wasmCached: false,
    cachedAssetCount: 0,
    updateAvailable: false,
    swError: null,
  };

  let waitingWorker: ServiceWorker | null = null;
  let reloadingForUpdate = false;
  let disposed = false;

  const emit = (patch: Partial<OfflinePwaStatus>) => {
    if (disposed) return;
    current = { ...current, ...patch };
    onStatus(current);
  };

  onStatus(current);

  let registration: ServiceWorkerRegistration | undefined;
  let lastCheck = 0;
  const checkUpdate = () => {
    if (!registration || document.hidden || !navigator.onLine || waitingWorker) return;
    if (Date.now() - lastCheck < 60_000) return;
    lastCheck = Date.now();
    void registration.update().catch(() => { lastCheck = 0; });
  };
  const handleOnline = () => {
    emit({ isOnline: true });
    checkUpdate();
  };
  const handleOffline = () => emit({ isOnline: false });
  if (typeof window !== 'undefined') {
    window.addEventListener('online', handleOnline);
    window.addEventListener('offline', handleOffline);
  }

  const refreshCacheAudit = async () => {
    const audit = await inspectOfflineCacheStatus();
    emit(audit);
  };

  const handleControllerChange = () => {
    void refreshCacheAudit();
    if (reloadingForUpdate && typeof window !== 'undefined') {
      window.location.reload();
    }
  };

  const attachWorkerStateListener = (worker: ServiceWorker | null) => {
    if (!worker) return;
    if (worker.state === 'activated') {
      emit({ swState: 'active' });
      void refreshCacheAudit();
      return;
    }
    worker.addEventListener('statechange', () => {
      if (worker.state === 'installed') {
        if (navigator.serviceWorker.controller) {
          waitingWorker = worker;
          emit({ swState: 'active', updateAvailable: true });
        } else {
          emit({ swState: 'active' });
        }
        void refreshCacheAudit();
      } else if (worker.state === 'activated') {
        emit({ swState: 'active' });
        void refreshCacheAudit();
      }
    });
  };

  if (swSupported && typeof document !== 'undefined') {
    navigator.serviceWorker.addEventListener(
      'controllerchange',
      handleControllerChange,
    );

    document.addEventListener('visibilitychange', checkUpdate);
    window.addEventListener('pageshow', checkUpdate);
    const swUrl = new URL('sw.js', document.baseURI).href;
    navigator.serviceWorker
      .register(swUrl, { updateViaCache: 'none' })
      .then((reg) => {
        if (disposed) return;
        registration = reg;
        if (reg.waiting) {
          waitingWorker = reg.waiting;
          emit({ swState: 'active', updateAvailable: true });
        } else if (reg.active) {
          emit({ swState: 'active' });
        }
        if (reg.installing) {
          attachWorkerStateListener(reg.installing);
        }

        reg.addEventListener('updatefound', () => {
          attachWorkerStateListener(reg.installing);
        });

        void refreshCacheAudit();
      })
      .catch((err) => {
        emit({
          swState: 'error',
          swError: err instanceof Error ? err.message : String(err),
        });
      });
  }

  return {
    applyUpdate: () => {
      if (waitingWorker) {
        reloadingForUpdate = true;
        waitingWorker.postMessage({ type: 'SKIP_WAITING' });
        // Fallback reload only if controllerchange does not fire promptly
        setTimeout(() => {
          if (reloadingForUpdate && typeof window !== 'undefined') {
            window.location.reload();
          }
        }, 1500);
      }
    },
    cleanup: () => {
      disposed = true;
      if (typeof window !== 'undefined') {
        window.removeEventListener('online', handleOnline);
        window.removeEventListener('offline', handleOffline);
      }
      if (swSupported) {
        document.removeEventListener('visibilitychange', checkUpdate);
        window.removeEventListener('pageshow', checkUpdate);
        navigator.serviceWorker.removeEventListener(
          'controllerchange',
          handleControllerChange,
        );
      }
    },
  };
}
