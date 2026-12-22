import {expect, it, vi} from 'vitest';
import {fireEvent, render, screen} from '@testing-library/react';
import {MemoryProbeModal} from '../components/MemoryProbeModal.tsx';
import {ForensicLab} from '../components/ForensicLab.tsx';
import {ProbeAuditRecord} from '../types/protocol.ts';
import {recordTactical, rollingRating, validProgress} from '../utils/tactical.ts';
import {SAMPLE_FORENSIC_REPORT, INITIAL_USER_MEMORY_PROFILE} from '../utils/sampleData.ts';
import {updateProfileFromReport} from '../utils/profile.ts';

function sample(code: number, score: number, expected = 1): ProbeAuditRecord {
  const base = SAMPLE_FORENSIC_REPORT.probeAudits[0]!;
  return {...base, accuracyRatio: score, weightedScore: score, probe: {
    ...base.probe, probeId:code, kind:'DeadCardInference',
    payload:{type:'Tactical', code, prompt:'Chọn đáp án phù hợp', options:code===5 ? ['Không','Có'] : []},
    expected:{type:'Count', count:expected},
  }};
}

it('keeps independent rolling windows and preserves existing profile statistics', () => {
  const start = recordTactical(undefined, Array.from({length:19}, () => sample(1,1)));
  expect(rollingRating(start).grade).toBeNull();
  const next = recordTactical(start, [sample(9,0)]);
  expect(rollingRating(next)).toEqual({count:20,score:88.4,grade:'A'});
  expect(rollingRating(recordTactical(next,[sample(9,0.8)])).score).toBe(87);
  const balanced = recordTactical(next, Array.from({length:21}, (_,i) => sample(5,0,i%2)));
  const profile = updateProfileFromReport({...INITIAL_USER_MEMORY_PROFILE,tactical:balanced},
    {...SAMPLE_FORENSIC_REPORT,probeAudits:[sample(3,0)]});
  expect(profile.errorEma).toEqual(INITIAL_USER_MEMORY_PROFILE.errorEma);
  expect(profile.tactical?.balance).toHaveLength(20);
  expect(profile.tactical?.balance[0]).toBe(true);
  expect(profile.tactical?.errors).toEqual([0,21,1,0,0,1]);
  expect(validProgress(JSON.parse(JSON.stringify(profile.tactical)))).toBe(true);
});

it('keeps the round accuracy separate from the rolling grade', () => {
  render(<ForensicLab report={{...SAMPLE_FORENSIC_REPORT,rawAccuracyPct:50,grade:'D',
    probeAudits:[sample(5,1),sample(2,0)]}} />);
  expect(screen.getByText('0/20 câu')).toBeTruthy();
  expect(screen.getByText('50.0%')).toBeTruthy();
  expect(screen.queryByText('D')).toBeNull();
});

it.each([[2,'39',39],[5,'Không',0]] as const)('submits a T0%i answer', (code, label, value) => {
  const onSubmit = vi.fn();
  const probe = sample(code,1).probe;
  render(<MemoryProbeModal probe={probe} memoryLevel={5} assistanceMode="CombatStandard"
    timerPolicy={{ type:'UntimedPractice' }} strictBlindProbeHand={false} onSubmit={onSubmit} />);
  const confirm = screen.getByRole('button',{name:'Xác nhận'});
  expect(confirm).toBeDisabled();
  fireEvent.click(screen.getByRole('button',{name:label}));
  fireEvent.click(confirm);
  expect(onSubmit).toHaveBeenCalledWith(probe.probeId,{type:'Count',count:value},expect.any(Number),false);
});
