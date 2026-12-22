import type { PlayerId } from '../types/protocol.ts';

const gold = '#f5d69c';
const ink = '#091f21';

// Draw the engraved features once and reflect them across the nose.
function Fox() {
  return <>
    <path fill="#d86b3c" d="M50 26L36 29 16 12Q14 31 20 46L12 61 23 60 20 67Q41 69 46 84H50Z" />
    <path fill="#843d32" d="M19 20L33 33 22 43ZM50 27L37 38 44 50Z"/>
    <path fill="#f59952" d="M50 27L42 44 23 44 37 30ZM20 45L41 51 16 57Z"/>
    <path fill="#ffebc8" d="M15 61L29 55 41 58 50 75V84Q39 70 21 67L29 63Z"/>
    <path fill={ink} d="M23 46Q39 48 44 60L47 69 39 59Q31 59 23 46Z"/>
    <path fill={gold} d="M30 51L40 55Q36 59 30 51Z"/>
    <path d="M18 16L35 31 50 26M24 37L22 29M28 45L41 49 47 57M17 59L26 55M31 66L42 71" fill="none" stroke={gold} strokeWidth="1.2"/>
  </>;
}

function Panther() {
  return <>
    <path fill={ink} d="M50 23L35 25C19 9 7 26 19 43L16 61 26 60 32 74 43 76 46 82H50Z" stroke="#70b4a6" strokeWidth="1.5"/>
    <path fill="#206866" d="M18 25Q24 19 32 28L21 38ZM50 24L36 28 22 43 41 46 49 59 44 40ZM19 56L26 46 35 59 27 55 31 62Z"/>
    <path fill="#469c8c" d="M42 28L27 41 38 38 33 43 46 45ZM30 62Q40 54 45 65L48 72 39 71Z"/>
    <path fill="#ffda7e" d="M27 45L43 50Q35 57 27 45Z"/>
    <path fill={ink} d="M34 46L37 52 38 48Z"/>
    <path fill="none" stroke={gold} strokeWidth="1.4" d="M18 35Q13 15 34 28M22 41L34 31M43 51L46 59M33 65L18 66M37 68L25 73M50 72L43 75 37 73"/>
  </>;
}

function Owl() {
  return <>
    <path fill="#955744" d="M50 20Q37 19 31 27L13 21 20 40Q10 72 50 87Z"/>
    <path fill="#d0965a" d="M50 23L40 29 50 43ZM17 26L28 44 48 47 39 37Z"/>
    <path fill="#f3deae" d="M19 42L45 48 50 61 47 77Q19 67 19 42Z"/>
    <path fill={ink} d="M16 29L45 44 50 59 45 57Q29 71 23 43Z"/>
    <circle cx="35" cy="49" r="8" fill="#ffbd53"/>
    <circle cx="35" cy="49" r="5" fill={ink}/>
    <circle cx="33" cy="47" r="1.7" fill="#fff4d4"/>
    <path stroke={gold} strokeWidth="1.7" fill="none" d="M14 23L43 40 50 50M26 32L37 31M39 24L46 28M24 64L33 73M34 70L45 80"/>
  </>;
}

export function BotPortrait({ seat }: { seat: PlayerId }) {
  const Animal = seat === 1 ? Fox : seat === 2 ? Panther : Owl;
  return (
    <svg className="bot-portrait" viewBox="0 0 100 100" aria-hidden="true" focusable="false">
      <circle cx="50" cy="50" r="49" fill={ink} />
      <circle cx="50" cy="50" r="46" fill={seat === 2 ? '#173b3f' : '#1e4140'} stroke="#bd9f68" strokeWidth="1.6"/>
      <circle cx="50" cy="50" r="41" fill="none" stroke={gold} strokeWidth="3" strokeDasharray="0.9 5.54" opacity=".48"/>
      <Animal/>
      <g transform="translate(100 0) scale(-1 1)"><Animal/></g>
      {seat === 3
        ? <path d="M44 58L50 51 56 58 50 69Z" fill="#f2ac47" stroke={ink} strokeWidth="2"/>
        : <path d={seat === 1 ? 'M43 74H57L50 82Z' : 'M42 62H58L50 71Z'} fill={ink} stroke={gold} strokeWidth="1.4" strokeLinejoin="round"/>}
      <path fill={gold} d="M50 9L53 13 50 17 47 13Z"/>
    </svg>
  );
}
