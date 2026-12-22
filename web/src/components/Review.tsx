import {useState} from 'react';
import {Action,ReviewTurn,TABLE_SEATS,PlayerId,TableWorkerResponse} from '../types/protocol.ts';
import {formatCardLabel,maskToCards} from '../utils/cards.ts';

function label(move:Action){
  return move.type==='Play'?maskToCards(move.combo.mask).map(formatCardLabel).join(' '):
    move.type==='Pass'?'Bỏ lượt':'Không chặt';
}
export function explain(r:ReviewTurn['reasons'][number]){
  switch(r.code){
    case 'BrokeComboIncreasedTurns': return `Phá bộ khiến số lượt cần để hết bài tăng từ ${r.before} lên ${r.after}.`;
    case 'FailedGatekeeping': return `${TABLE_SEATS[r.threatSeat as PlayerId]?.name} chỉ còn ${r.threatCards} lá. Hãy chặn đường về của cửa dưới.`;
    case 'ExposedPigToBombRisk': return `Ra heo lúc này có rủi ro bị chặt. Tỷ lệ bị chặt trong mô phỏng là ${Math.round(100*r.bombProb)}%.`;
    case 'MissedTempoSteal': return 'Bạn đã bỏ qua cơ hội giành cái để chủ động mở bộ tiếp theo.';
    case 'MissedPigDumpRiskThoi': return 'Giữ heo thêm một vòng làm tăng nguy cơ thối khi đối thủ về.';
    case 'FailedAntiCong': return 'Bạn chưa đánh được lá nào. Nên tranh thủ ra bài để tránh cóng.';
    case 'WastedHighControlCard': return 'Có thể giữ lại lá lớn để giành cái ở vòng sau.';
    default: return 'Nước thay thế cho điểm trung bình cao hơn trong mô phỏng.';
  }
}

export function Review({review,baseline,score,replay,saved}:{
  review?:Extract<TableWorkerResponse,{type:'REVIEW'}>;baseline?:number;score?:number;
  saved:boolean; replay:(index:number,shuffle:boolean)=>void;
}){
  const [shuffle,setShuffle]=useState(false);
  const [index,select]=useState(0);
  const turns=review?.turns??[];
  const key=turns.filter(t=>t.deep && t.evLoss>=.4).sort((a,b)=>b.evLoss-a.evLoss).slice(0,3);
  const selected=turns[index];
  return <section className="editorial-section" data-testid="review">
    <h2 className="editorial-heading">Quyết định trong ván vừa chơi</h2>
    {baseline!==undefined && <p>Ván gốc {baseline} điểm · Đánh lại {score} điểm</p>}
    {!saved && <p>Không thể lưu đầy đủ dữ liệu luyện tập trên thiết bị.</p>}
    {!review?'Đang phân tích…':review.error?'Chưa thể phân tích ván này.':!turns.length?'Bạn chưa có lượt quyết định.':<>
      <p>{turns.length} lượt · {Math.round(review.elapsed)} ms · Điểm dự kiến từ mô phỏng</p>
      {!key.length && <p>Không phát hiện bước ngoặt mất từ 0,4 điểm.</p>}
      {key.map(t=><article key={t.turnIndex} style={{marginBlock:'1rem',lineHeight:1.6}}>
        <strong>Lượt {turns.indexOf(t)+1} · {({Good:'Ổn',Blunder:'Sai lầm lớn',Mistake:'Sai lầm',Inaccuracy:'Chưa tối ưu'})[t.severity]} · −{t.evLoss.toFixed(2)} điểm</strong>
        <p>{label(t.playerMove)} → {label(t.bestMove)}</p>
        <p>Khả năng về nhất ước tính · đã đánh {Math.round(100*t.winProbAfter)}% · gợi ý {Math.round(100*t.winProbBefore)}%</p>
        {t.reasons.map((r,i)=><p key={i}>{explain(r)}</p>)}
        <button className="btn-link" onClick={()=>replay(t.turnIndex,shuffle)}>Đánh lại từ đây</button>
      </article>)}
      <label><input type="checkbox" checked={shuffle} onChange={e=>setShuffle(e.target.checked)}/> Xáo lại bài ẩn theo xác suất</label>
      <div style={{display:'flex',flexWrap:'wrap',gap:10,marginTop:14}}>
        <select aria-label="Chọn lượt đánh lại" value={index} onChange={e=>select(+e.target.value)} style={{maxWidth:'100%',padding:9}}>
          {turns.map((t,i)=><option key={t.turnIndex} value={i}>Lượt {i+1} · {label(t.playerMove)}</option>)}
        </select>
        {selected && <button className="btn btn--secondary" onClick={()=>replay(selected.turnIndex,shuffle)}>Đánh lại lượt đã chọn</button>}
      </div>
    </>}
  </section>;
}
