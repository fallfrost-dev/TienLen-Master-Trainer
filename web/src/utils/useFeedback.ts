import { useCallback, useEffect, useRef, useState } from 'react';
import type { Effects } from './storage.ts';

export type Cue = 'deal' | 'pick' | 'play' | 'end';

export function useFeedback(settings: Effects) {
  const [reduce, setReduce] = useState(() =>
    window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false);
  const audio = useRef<AudioContext | null>(null);
  const paper = useRef<AudioBuffer | null>(null);
  const idle = useRef<number | undefined>(undefined);
  const rest = useCallback(() => {
    window.clearTimeout(idle.current);
    idle.current = window.setTimeout(() => {
      void audio.current?.suspend().catch(() => {});
    }, 15000);
  }, []);
  const prefs = useRef(settings);
  prefs.current = settings;

  useEffect(() => {
    const query = window.matchMedia?.('(prefers-reduced-motion: reduce)');
    const change = () => setReduce(!!query?.matches);
    const pause = () => { if (document.hidden) void audio.current?.suspend().catch(() => {}); };
    query?.addEventListener('change', change);
    document.addEventListener('visibilitychange', pause);
    return () => {
      query?.removeEventListener('change', change);
      document.removeEventListener('visibilitychange', pause);
      window.clearTimeout(idle.current);
      void audio.current?.close();
      audio.current = null;
      paper.current = null;
    };
  }, []);

  // iOS needs the context to be unlocked from a gesture.
  const unlock = useCallback(() => {
    if (!prefs.current.sound || !window.AudioContext) return;
    try {
      rest();
      const ctx = audio.current ??= new AudioContext();
      if (ctx.state !== 'running') void ctx.resume().catch(() => {});
      if (!paper.current) {
        const buffer = ctx.createBuffer(1, Math.ceil(ctx.sampleRate * .16), ctx.sampleRate);
        const data = buffer.getChannelData(0);
        for (let i = 0; i < data.length; i++) data[i] = Math.random() * 2 - 1;
        paper.current = buffer;
      }
    } catch { /* A denied audio session must never interrupt play. */ }
  }, [rest]);

  const cue = useCallback((kind: Cue) => {
    if (document.hidden) return;
    const { sound, volume, haptics } = prefs.current;
    if (kind === 'pick' && haptics) navigator.vibrate?.(7);
    const ctx = audio.current;
    if (!sound || !volume || !ctx || !paper.current) return;
    if (ctx.state === 'suspended') void ctx.resume().catch(() => {});
    rest();
    const at = ctx.currentTime;
    const notes = kind === 'end' ? [392, 493.88, 587.33] :
      kind === 'deal' ? [900, 1200, 1000, 1450, 1280] : [kind === 'pick' ? 1850 : 740];
    notes.forEach((frequency, i) => {
      const tone = kind === 'end';
      const t = at + i * (tone ? .11 : .087);
      const duration = tone ? .38 : kind === 'pick' ? .046 : .115;
      const gain = ctx.createGain();
      gain.gain.setValueAtTime(0, t);
      gain.gain.linearRampToValueAtTime(volume * (tone ? .001 : .004), t + .006);
      gain.gain.exponentialRampToValueAtTime(.0001, t + duration);
      gain.connect(ctx.destination);
      if (tone) {
        const osc = ctx.createOscillator();
        osc.frequency.value = frequency;
        osc.connect(gain);
        osc.start(t);
        osc.stop(t + duration);
      } else {
        const source = ctx.createBufferSource();
        source.buffer = paper.current;
        const filter = ctx.createBiquadFilter();
        filter.type = 'bandpass';
        filter.frequency.setValueAtTime(frequency * 1.8, t);
        filter.frequency.exponentialRampToValueAtTime(frequency * .6, t + duration);
        source.connect(filter).connect(gain);
        source.start(t, 0, duration);
      }
    });
  }, [rest]);
  return { cue, unlock, motion: settings.motion && !reduce };
}
