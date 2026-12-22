import {useEffect, useState} from 'react';
import {curated, personalPuzzles, puzzleKey, topics, type Puzzle} from '../utils/puzzles.ts';
import './puzzles.css';

function shuffled(options: string[]) {
  const result = options.slice();
  for (let n = result.length - 1; n > 0; n--) {
    const i = Math.floor(Math.random() * (n + 1));
    [result[i], result[n]] = [result[n]!, result[i]!];
  }
  return result;
}

function Attempt({puzzle}: {puzzle: Puzzle}) {
  const [choices] = useState(() => shuffled(puzzle.options));
  const [picked, pick] = useState('');
  return <>
    <p>{puzzle.prompt}</p>
    {puzzle.table && <span className="setting-hint">Trên bàn · {puzzle.table}</span>}
    <div className="puzzle-hand" aria-label="Bài trên tay">
      {puzzle.hand.split(' ').map(card =>
        <span key={card} data-red={/[♦♥]/.test(card)}>{card}</span>)}
    </div>
    <div className="puzzle-options">
      {choices.map(option =>
        <button key={option} type="button" disabled={!!picked} aria-pressed={picked === option}
          data-answer={!!picked && option === puzzle.answer}
          onClick={() => pick(option)}>{option}</button>)}
    </div>
    <div role="status">
      {picked && <><strong>{picked === puzzle.answer ? 'Chính xác.' : 'Nên chọn ' + puzzle.answer + '.'}</strong> {puzzle.explanation}</>}
    </div>
  </>;
}

export function Puzzles() {
  const [personal, setPersonal] = useState(personalPuzzles);
  const [topic, setTopic] = useState(0);
  const [index, setIndex] = useState(0);
  const puzzles = curated[topic] ?? personal;
  const puzzle = puzzles[index];
  useEffect(() => {
    const refresh = () => { setPersonal(personalPuzzles()); setIndex(0); };
    window.addEventListener(puzzleKey, refresh);
    return () => window.removeEventListener(puzzleKey, refresh);
  }, []);
  return <section className="editorial-section puzzles" aria-label="Thế bài chiến thuật">
    <div className="editorial-header-row">
      <h2 className="editorial-heading">Thế bài chiến thuật</h2>
      <span className="editorial-meta">{puzzle ? (index + 1) + ' / ' + puzzles.length : ''}</span>
    </div>
    <select aria-label="Chủ đề thế bài" value={topic} onChange={e => {
      setTopic(Number(e.target.value)); setIndex(0);
    }}>
      {topics.map((name, i) => <option key={name} value={i}>
        {name} ({(curated[i] ?? personal).length})
      </option>)}
    </select>
    {puzzle ? <>
      <Attempt puzzle={puzzle} key={topic + '-' + index + puzzle.hand + JSON.stringify(puzzle.options)}/>
      <div className="puzzle-nav">
        <button className="btn-link" type="button" disabled={!index} onClick={() => setIndex(index - 1)}>Thế trước</button>
        <button className="btn-link" type="button" onClick={() => {
          if (index + 1 === puzzles.length) { setIndex(0); setTopic((topic + 1) % curated.length); }
          else setIndex(index + 1);
        }}>{index + 1 === puzzles.length ? 'Đổi chủ đề' : 'Thế tiếp theo'}</button>
      </div>
    </> : <p className="setting-hint">Các nước sai từ 1,4 điểm kỳ vọng sẽ tự lưu ở đây sau khi phân tích ván đấu.</p>}
  </section>;
}
