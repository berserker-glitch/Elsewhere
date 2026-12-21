import { useId } from 'react'

// A static, scalable folder for the first-run screen and the workspace list.
// No animation loop or canvas is needed while the desktop window is idle.
export function FolderArt({ small = false }: { small?: boolean }) {
  const id = useId().replace(/:/g, '')
  const fill = (name: string) => 'url(#' + id + name + ')'
  return (
    <svg
      className={small ? 'folder-art small' : 'folder-art'}
      viewBox={small ? '35 24 180 142' : '-18 -10 290 210'}
      fill="none"
      aria-hidden
    >
      <defs>
        <linearGradient id={id + 'back'} x1=".2" y1="0" x2=".8" y2="1">
          <stop stopColor="#9ae68a" />
          <stop offset=".2" stopColor="#62c983" />
          <stop offset=".52" stopColor="#25825c" />
          <stop offset="1" stopColor="#185138" />
        </linearGradient>
        <linearGradient id={id + 'front'} x1=".3" y1="0" x2=".64" y2="1">
          <stop stopColor="#a4ef85" />
          <stop offset=".12" stopColor="#8ee784" />
          <stop offset=".55" stopColor="#5dce79" />
          <stop offset="1" stopColor="#3aaf70" />
        </linearGradient>
        <linearGradient id={id + 'paper'} x1=".1" y1="0" x2=".2" y2="1">
          <stop stopColor="#f9fdfb" />
          <stop offset=".35" stopColor="#d4e2dc" />
          <stop offset=".7" stopColor="#a9bdb2" />
        </linearGradient>
        <linearGradient id={id + 'edge'} x1=".58" y1="0" x2=".4" y2="1">
          <stop stopColor="#ebffba" />
          <stop offset=".27" stopColor="#ccffd3" stopOpacity=".44" />
          <stop offset="1" stopColor="#befbd9" stopOpacity=".1" />
        </linearGradient>
        <linearGradient id={id + 'sheen'} x1="0" y1=".3" x2=".95" y2=".6">
          <stop stopColor="white" stopOpacity=".16" />
          <stop offset=".42" stopColor="white" stopOpacity="0" />
          <stop offset="1" stopColor="#02784e" stopOpacity=".24" />
        </linearGradient>
        <linearGradient id={id + 'plate'} x1=".25" y1="0" x2=".7" y2="1">
          <stop stopColor="#3a3e42" />
          <stop offset="1" stopColor="#232629" />
        </linearGradient>
        <linearGradient id={id + 'infinity'} x1="0" y1=".1" x2=".7" y2=".9">
          <stop stopColor="#034d36" />
          <stop offset="1" stopColor="#148357" />
        </linearGradient>
        <path
          id={id + 'mark'}
          d="M0 0C-6 -6 -12 -13 -20 -13C-36 -13 -36 13 -20 13C-12 13 -6 6 0 0C6 -6 12 -13 20 -13C36 -13 36 13 20 13C12 13 6 6 0 0Z"
        />
        <rect id={id + 'chip'} x="-21" y="-21" width="42" height="42" rx="12" />
        <filter id={id + 'blur'} x="-40%" y="-350%" width="180%" height="800%">
          <feGaussianBlur stdDeviation="7" />
        </filter>
        <path
          id={id + 'panel'}
          d="M54 86Q54 74 67 74H111Q117 74 122 70L129 64Q133 61 140 61H200Q212 61 210 74L199 143Q197 156 184 156H63Q51 156 51 144Z"
        />
      </defs>
      {!small && (
        <>
          <ellipse cx="129" cy="162" rx="78" ry="6" fill="#000" opacity=".64" filter={fill('blur')} />
          <path
            d="M12 121C-3 73 3 31 73 23S222 7 238 47S255 123 213 150S65 200 12 121Z"
            stroke="#a4e9b9"
            strokeOpacity=".47"
            strokeWidth="1.5"
            strokeDasharray="1 6"
            strokeLinecap="round"
          />
          <g fill="#a9eaa3">
            <circle cx="25" cy="40" r="3.2" />
            <circle cx="202" cy="157" r="3.2" />
          </g>
        </>
      )}
      <g transform={small ? 'translate(0 -3)' : 'rotate(-7 124 100)'}>
        <path
          d="M38 44Q38 31 52 31H88Q96 31 101 37L107 44Q111 49 119 49H182Q195 49 195 62V144Q195 158 181 158H58Q46 158 45 145Z"
          fill="#1d6544"
          transform="translate(0 2)"
        />
        <path
          d="M38 44Q38 31 52 31H88Q96 31 101 37L107 44Q111 49 119 49H182Q195 49 195 62V144Q195 158 181 158H58Q46 158 45 145Z"
          fill={fill('back')}
          stroke={fill('edge')}
          strokeWidth="1.4"
        />
        <g transform="rotate(-5 115 95)">
          <rect x="55" y="44" width="125" height="95" rx="6" fill="#193e34" fillOpacity=".42" />
          <rect x="55" y="41" width="125" height="95" rx="6" fill={fill('paper')} />
          {!small && (
            <path d="M66 51H127M66 56H143" stroke="#abbcb4" strokeWidth="2" strokeLinecap="round" />
          )}
        </g>
        <rect x="55" y="54" width="137" height="89" rx="6" fill="#294b37" opacity=".35" />
        <rect
          x="55"
          y="52"
          width="137"
          height="89"
          rx="6"
          fill={fill('paper')}
          stroke="white"
          strokeWidth=".8"
        />
        <path d="M61 72H108L132 58H188V87H61Z" fill="#1e6643" opacity=".21" filter={fill('blur')} />
        <use href={'#' + id + 'panel'} transform="translate(-1 3)" fill="#257851" />
        <use href={'#' + id + 'panel'} fill={fill('front')} />
        <use href={'#' + id + 'panel'} fill={fill('sheen')} stroke={fill('edge')} strokeWidth="1.6" />
        {!small && (
          <>
            <path
              d="M64 77H108Q116 77 122 73L133 65Q135 64 142 64H201"
              stroke="#fff"
              opacity=".18"
              strokeWidth="1.6"
              strokeLinecap="round"
            />
            <g transform="translate(127 113) skewX(-7)" strokeWidth="8">
              <use href={'#' + id + 'mark'} stroke="#ddffc9" transform="translate(0 2)" opacity=".46" />
              <use href={'#' + id + 'mark'} stroke={fill('infinity')} opacity=".9" />
            </g>
          </>
        )}
      </g>
      {!small &&
        [false, true].map((laptop) => (
          <g
            key={String(laptop)}
            transform={laptop ? 'translate(21 136) rotate(-6)' : 'translate(226 32) rotate(7)'}
          >
            <use href={'#' + id + 'chip'} fill="#050909" opacity=".5" transform="translate(0 2.6)" />
            <use href={'#' + id + 'chip'} fill={fill('plate')} stroke={fill('edge')} strokeWidth="1.1" />
            <g stroke="#ecf6f0" strokeWidth="1.75" strokeLinejoin="round" strokeLinecap="round">
              {laptop ? (
                <>
                  <rect x="-9" y="-7.5" width="18" height="12.5" rx="1.8" />
                  <path d="M-12 8H12" />
                </>
              ) : (
                <>
                  <rect x="-10" y="-8" width="20" height="13.5" rx="2" />
                  <path d="M0 6V9M-5 9H5" />
                </>
              )}
            </g>
            <circle cx="16.5" cy="16.5" r="5" fill="#9de8a1" stroke="#1b2220" strokeWidth="2.5" />
          </g>
        ))}
    </svg>
  )
}
