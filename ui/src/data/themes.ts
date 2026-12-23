import type { GxTheme } from '../types';

export const GX_THEMES: GxTheme[] = [
  {
    id: 'agy',
    name: 'AGY Dark',
    group: 'Default',
    accent: '#2dd4bf',
    accent2: '#5eead4',
    bg: '#060910',
    surface: '#0d131f',
    glyph: 'G',
    emblemUri: "data:image/svg+xml;utf8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%20128%20128%22%3E%3Cdefs%3E%3ClinearGradient%20id%3D%22g%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%221%22%20y2%3D%221%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%235eead4%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%230ea5e9%22%2F%3E%3C%2FlinearGradient%3E%3C%2Fdefs%3E%3Cpolygon%20points%3D%2264%2C8%20112%2C36%20112%2C92%2064%2C120%2016%2C92%2016%2C36%22%20fill%3D%22none%22%20stroke%3D%22url%28%23g%29%22%20stroke-width%3D%225%22%20stroke-linejoin%3D%22round%22%2F%3E%3Cpolygon%20points%3D%2264%2C20%20101%2C41%20101%2C87%2064%2C108%2027%2C87%2027%2C41%22%20fill%3D%22rgba%2845%2C212%2C191%2C0.08%29%22%20stroke%3D%22%232dd4bf%22%20stroke-opacity%3D%220.35%22%20stroke-width%3D%221.5%22%2F%3E%3Cpath%20d%3D%22M64%2026%20L94%2088%20L79%2088%20L64%2056%20L49%2088%20L34%2088%20Z%22%20fill%3D%22url%28%23g%29%22%2F%3E%3Cpolygon%20points%3D%2264%2C74%2073%2C90%2055%2C90%22%20fill%3D%22%23e0f2fe%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2240%22%20r%3D%223.5%22%20fill%3D%22%23f0fdfa%22%2F%3E%3C%2Fsvg%3E",
  },
  {
    id: 'botw',
    name: 'BOTW Sheikah Slate',
    group: 'Zelda',
    accent: '#38e8ff',
    accent2: '#f59e0b',
    bg: '#050a12',
    surface: '#0c1624',
    glyph: 'S',
    emblemUri: "data:image/svg+xml;utf8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%20128%20128%22%3E%3Cdefs%3E%3ClinearGradient%20id%3D%22c%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%220%22%20y2%3D%221%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%237df9ff%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%230ea5e9%22%2F%3E%3C%2FlinearGradient%3E%3CradialGradient%20id%3D%22gl%22%20cx%3D%2250%25%22%20cy%3D%2250%25%22%20r%3D%2250%25%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%2338e8ff%22%20stop-opacity%3D%220.55%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%2338e8ff%22%20stop-opacity%3D%220%22%2F%3E%3C%2FradialGradient%3E%3C%2Fdefs%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2260%22%20r%3D%2246%22%20fill%3D%22url%28%23gl%29%22%2F%3E%3Cpath%20d%3D%22M64%2010%20L69%2029%20L59%2029%20Z%22%20fill%3D%22url%28%23c%29%22%2F%3E%3Cpath%20d%3D%22M35%2019%20L49%2035%20L40%2040%20Z%22%20fill%3D%22url%28%23c%29%22%2F%3E%3Cpath%20d%3D%22M93%2019%20L88%2040%20L79%2035%20Z%22%20fill%3D%22url%28%23c%29%22%2F%3E%3Cpath%20d%3D%22M12%2060%20Q64%2016%20116%2060%20Q64%2096%2012%2060%20Z%22%20fill%3D%22rgba%286%2C24%2C42%2C0.45%29%22%20stroke%3D%22url%28%23c%29%22%20stroke-width%3D%225.5%22%20stroke-linejoin%3D%22round%22%2F%3E%3Cpath%20d%3D%22M24%2060%20Q64%2028%20104%2060%22%20fill%3D%22none%22%20stroke%3D%22%23f59e0b%22%20stroke-opacity%3D%220.7%22%20stroke-width%3D%222%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2258%22%20r%3D%2219%22%20fill%3D%22none%22%20stroke%3D%22url%28%23c%29%22%20stroke-width%3D%225%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2258%22%20r%3D%229.5%22%20fill%3D%22%237df9ff%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2258%22%20r%3D%224%22%20fill%3D%22%2307131f%22%2F%3E%3Cpath%20d%3D%22M64%2086%20C64%2086%2053%20102%2053%20110%20C53%20116%2058%20121%2064%20121%20C70%20121%2075%20116%2075%20110%20C75%20102%2064%2086%2064%2086%20Z%22%20fill%3D%22none%22%20stroke%3D%22url%28%23c%29%22%20stroke-width%3D%224.5%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%22110%22%20r%3D%224%22%20fill%3D%22%23f59e0b%22%2F%3E%3C%2Fsvg%3E",
  },
  {
    id: 'totk',
    name: 'TOTK Zonai',
    group: 'Zelda',
    accent: '#4ade80',
    accent2: '#eab308',
    bg: '#060d0a',
    surface: '#0e1a15',
    glyph: 'Z',
    emblemUri: "data:image/svg+xml;utf8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%20128%20128%22%3E%3Cdefs%3E%3ClinearGradient%20id%3D%22z1%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%221%22%20y2%3D%221%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%2386efac%22%2F%3E%3Cstop%20offset%3D%2255%25%22%20stop-color%3D%22%2322c55e%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%23eab308%22%2F%3E%3C%2FlinearGradient%3E%3ClinearGradient%20id%3D%22z2%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%221%22%20y2%3D%220%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%23fde047%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%23ca8a04%22%2F%3E%3C%2FlinearGradient%3E%3C%2Fdefs%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2264%22%20r%3D%2254%22%20fill%3D%22none%22%20stroke%3D%22url%28%23z1%29%22%20stroke-width%3D%225%22%20stroke-dasharray%3D%2222%208%206%208%22%20stroke-linecap%3D%22round%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2264%22%20r%3D%2243%22%20fill%3D%22rgba%2874%2C222%2C128%2C0.07%29%22%20stroke%3D%22url%28%23z2%29%22%20stroke-width%3D%222.5%22%2F%3E%3Cpath%20d%3D%22M64%2021%20A43%2043%200%200%201%20107%2064%20A34%2034%200%200%201%2064%2098%20A25%2025%200%200%201%2039%2064%20A16%2016%200%200%201%2064%2048%22%20fill%3D%22none%22%20stroke%3D%22%234ade80%22%20stroke-width%3D%225.5%22%20stroke-linecap%3D%22round%22%2F%3E%3Cpolygon%20points%3D%2264%2C34%2086%2C74%2042%2C74%22%20fill%3D%22none%22%20stroke%3D%22url%28%23z2%29%22%20stroke-width%3D%224%22%20stroke-linejoin%3D%22round%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2261%22%20r%3D%228%22%20fill%3D%22%2386efac%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2261%22%20r%3D%223.5%22%20fill%3D%22%2306110d%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2210%22%20r%3D%224%22%20fill%3D%22%23fde047%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%22118%22%20r%3D%224%22%20fill%3D%22%23fde047%22%2F%3E%3Ccircle%20cx%3D%2210%22%20cy%3D%2264%22%20r%3D%224%22%20fill%3D%22%234ade80%22%2F%3E%3Ccircle%20cx%3D%22118%22%20cy%3D%2264%22%20r%3D%224%22%20fill%3D%22%234ade80%22%2F%3E%3C%2Fsvg%3E",
  },
  {
    id: 'oot',
    name: 'Ocarina of Time',
    group: 'Zelda',
    accent: '#10b981',
    accent2: '#facc15',
    bg: '#050c09',
    surface: '#0c1813',
    glyph: 'O',
    emblemUri: "data:image/svg+xml;utf8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%20128%20128%22%3E%3Cdefs%3E%3ClinearGradient%20id%3D%22tf%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%220.4%22%20y2%3D%221%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%23fef08a%22%2F%3E%3Cstop%20offset%3D%2255%25%22%20stop-color%3D%22%23facc15%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%23b45309%22%2F%3E%3C%2FlinearGradient%3E%3ClinearGradient%20id%3D%22em%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%221%22%20y2%3D%221%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%236ee7b7%22%2F%3E%3Cstop%20offset%3D%2250%25%22%20stop-color%3D%22%2310b981%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%23047857%22%2F%3E%3C%2FlinearGradient%3E%3C%2Fdefs%3E%3Cpath%20d%3D%22M22%2086%20C12%2066%2020%2036%2042%2026%22%20fill%3D%22none%22%20stroke%3D%22%2310b981%22%20stroke-opacity%3D%220.65%22%20stroke-width%3D%223%22%20stroke-linecap%3D%22round%22%2F%3E%3Cpath%20d%3D%22M106%2086%20C116%2066%20108%2036%2086%2026%22%20fill%3D%22none%22%20stroke%3D%22%2310b981%22%20stroke-opacity%3D%220.65%22%20stroke-width%3D%223%22%20stroke-linecap%3D%22round%22%2F%3E%3Cpolygon%20points%3D%2264%2C14%2088%2C56%2040%2C56%22%20fill%3D%22url%28%23tf%29%22%20stroke%3D%22%23fef9c3%22%20stroke-width%3D%221.8%22%20stroke-linejoin%3D%22round%22%2F%3E%3Cpolygon%20points%3D%2240%2C59%2064%2C101%2016%2C101%22%20fill%3D%22url%28%23tf%29%22%20stroke%3D%22%23fef9c3%22%20stroke-width%3D%221.8%22%20stroke-linejoin%3D%22round%22%2F%3E%3Cpolygon%20points%3D%2288%2C59%20112%2C101%2064%2C101%22%20fill%3D%22url%28%23tf%29%22%20stroke%3D%22%23fef9c3%22%20stroke-width%3D%221.8%22%20stroke-linejoin%3D%22round%22%2F%3E%3Cpolygon%20points%3D%2264%2C62%2076%2C78%2064%2C95%2052%2C78%22%20fill%3D%22url%28%23em%29%22%20stroke%3D%22%23d1fae5%22%20stroke-width%3D%222%22%20stroke-linejoin%3D%22round%22%2F%3E%3Cpolygon%20points%3D%2264%2C66%2071%2C78%2064%2C89%2057%2C78%22%20fill%3D%22%23a7f3d0%22%20fill-opacity%3D%220.45%22%2F%3E%3Cpath%20d%3D%22M40%20112%20Q64%20122%2088%20112%22%20fill%3D%22none%22%20stroke%3D%22%23facc15%22%20stroke-width%3D%223%22%20stroke-linecap%3D%22round%22%2F%3E%3C%2Fsvg%3E",
  },
  {
    id: 'mm',
    name: "Majora's Mask",
    group: 'Zelda',
    accent: '#c084fc',
    accent2: '#fbbf24',
    bg: '#090611',
    surface: '#150f24',
    glyph: 'M',
    emblemUri: "data:image/svg+xml;utf8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%20128%20128%22%3E%3Cdefs%3E%3ClinearGradient%20id%3D%22mk%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%220%22%20y2%3D%221%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%237e22ce%22%2F%3E%3Cstop%20offset%3D%2260%25%22%20stop-color%3D%22%234c1d95%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%23be123c%22%2F%3E%3C%2FlinearGradient%3E%3C%2Fdefs%3E%3Cg%20stroke-linejoin%3D%22round%22%3E%3Cpolygon%20points%3D%2228%2C28%2011%2C13%2038%2C21%22%20fill%3D%22%23fbbf24%22%2F%3E%3Cpolygon%20points%3D%22100%2C28%20117%2C13%2090%2C21%22%20fill%3D%22%23fbbf24%22%2F%3E%3Cpolygon%20points%3D%2220%2C48%204%2C40%2022%2C59%22%20fill%3D%22%232dd4bf%22%2F%3E%3Cpolygon%20points%3D%22108%2C48%20124%2C40%20106%2C59%22%20fill%3D%22%232dd4bf%22%2F%3E%3Cpolygon%20points%3D%2224%2C72%208%2C78%2030%2C83%22%20fill%3D%22%23f43f5e%22%2F%3E%3Cpolygon%20points%3D%22104%2C72%20120%2C78%2098%2C83%22%20fill%3D%22%23f43f5e%22%2F%3E%3Cpolygon%20points%3D%2240%2C94%2026%2C112%2050%2C101%22%20fill%3D%22%23fbbf24%22%2F%3E%3Cpolygon%20points%3D%2288%2C94%20102%2C112%2078%2C101%22%20fill%3D%22%23fbbf24%22%2F%3E%3C%2Fg%3E%3Cpath%20d%3D%22M64%20112%20C34%2094%2020%2066%2024%2041%20C27%2024%2044%2018%2064%2034%20C84%2018%20101%2024%20104%2041%20C108%2066%2094%2094%2064%20112%20Z%22%20fill%3D%22url%28%23mk%29%22%20stroke%3D%22%23fbbf24%22%20stroke-width%3D%223.5%22%2F%3E%3Cpath%20d%3D%22M64%2036%20L64%2098%22%20stroke%3D%22%23c084fc%22%20stroke-opacity%3D%220.45%22%20stroke-width%3D%222.5%22%2F%3E%3Cpath%20d%3D%22M40%2036%20L64%2052%20L88%2036%22%20fill%3D%22none%22%20stroke%3D%22%23f59e0b%22%20stroke-width%3D%222.5%22%2F%3E%3Ccircle%20cx%3D%2246%22%20cy%3D%2259%22%20r%3D%2213.5%22%20fill%3D%22%23fde047%22%20stroke%3D%22%23f97316%22%20stroke-width%3D%223%22%2F%3E%3Ccircle%20cx%3D%2282%22%20cy%3D%2259%22%20r%3D%2213.5%22%20fill%3D%22%23fde047%22%20stroke%3D%22%23f97316%22%20stroke-width%3D%223%22%2F%3E%3Ccircle%20cx%3D%2246%22%20cy%3D%2259%22%20r%3D%228%22%20fill%3D%22%23ea580c%22%2F%3E%3Ccircle%20cx%3D%2282%22%20cy%3D%2259%22%20r%3D%228%22%20fill%3D%22%23ea580c%22%2F%3E%3Ccircle%20cx%3D%2246%22%20cy%3D%2259%22%20r%3D%224%22%20fill%3D%22%231e0a33%22%2F%3E%3Ccircle%20cx%3D%2282%22%20cy%3D%2259%22%20r%3D%224%22%20fill%3D%22%231e0a33%22%2F%3E%3Ccircle%20cx%3D%2244%22%20cy%3D%2257%22%20r%3D%221.6%22%20fill%3D%22%23fff%22%2F%3E%3Ccircle%20cx%3D%2280%22%20cy%3D%2257%22%20r%3D%221.6%22%20fill%3D%22%23fff%22%2F%3E%3Cpath%20d%3D%22M44%2082%20L54%2088%20L64%2081%20L74%2088%20L84%2082%22%20fill%3D%22none%22%20stroke%3D%22%232dd4bf%22%20stroke-width%3D%223%22%20stroke-linecap%3D%22round%22%20stroke-linejoin%3D%22round%22%2F%3E%3C%2Fsvg%3E",
  },
  {
    id: 'ww',
    name: 'Wind Waker',
    group: 'Zelda',
    accent: '#38bdf8',
    accent2: '#fde047',
    bg: '#050a12',
    surface: '#0c1625',
    glyph: 'W',
    emblemUri: "data:image/svg+xml;utf8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%20128%20128%22%3E%3Cdefs%3E%3ClinearGradient%20id%3D%22sl%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%221%22%20y2%3D%221%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%23ffffff%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%23bae6fd%22%2F%3E%3C%2FlinearGradient%3E%3ClinearGradient%20id%3D%22wv%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%221%22%20y2%3D%220%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%230284c7%22%2F%3E%3Cstop%20offset%3D%2250%25%22%20stop-color%3D%22%2338bdf8%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%237dd3fc%22%2F%3E%3C%2FlinearGradient%3E%3C%2Fdefs%3E%3Cpath%20d%3D%22M18%2034%20C34%2020%2056%2020%2068%2030%20C76%2036%2074%2047%2064%2047%20C56%2047%2054%2040%2059%2036%22%20fill%3D%22none%22%20stroke%3D%22%23fde047%22%20stroke-width%3D%224.5%22%20stroke-linecap%3D%22round%22%2F%3E%3Cpath%20d%3D%22M26%2048%20C40%2040%2054%2042%2062%2049%22%20fill%3D%22none%22%20stroke%3D%22%237dd3fc%22%20stroke-opacity%3D%220.7%22%20stroke-width%3D%223%22%20stroke-linecap%3D%22round%22%2F%3E%3Cline%20x1%3D%2264%22%20y1%3D%2216%22%20x2%3D%2264%22%20y2%3D%2286%22%20stroke%3D%22%23f59e0b%22%20stroke-width%3D%225%22%20stroke-linecap%3D%22round%22%2F%3E%3Cpath%20d%3D%22M64%2020%20C94%2028%20104%2054%2096%2078%20C82%2074%2070%2076%2064%2080%20Z%22%20fill%3D%22url%28%23sl%29%22%20stroke%3D%22%2338bdf8%22%20stroke-width%3D%223%22%20stroke-linejoin%3D%22round%22%2F%3E%3Cpolygon%20points%3D%2278%2C40%2085%2C52%2071%2C52%22%20fill%3D%22%23facc15%22%2F%3E%3Cpolygon%20points%3D%2271%2C54%2078%2C66%2064%2C66%22%20fill%3D%22%23facc15%22%2F%3E%3Cpolygon%20points%3D%2285%2C54%2092%2C66%2078%2C66%22%20fill%3D%22%23facc15%22%2F%3E%3Cpath%20d%3D%22M28%2084%20L96%2084%20C91%2095%2078%2099%2062%2099%20C44%2099%2033%2094%2028%2084%20Z%22%20fill%3D%22%23dc2626%22%20stroke%3D%22%23fde047%22%20stroke-width%3D%222.5%22%2F%3E%3Cpath%20d%3D%22M10%20102%20Q26%2088%2042%20102%20T74%20102%20T106%20102%20Q114%2096%20120%20100%22%20fill%3D%22none%22%20stroke%3D%22url%28%23wv%29%22%20stroke-width%3D%226.5%22%20stroke-linecap%3D%22round%22%2F%3E%3Cpath%20d%3D%22M18%20115%20Q38%20104%2058%20115%20T98%20115%20T118%20112%22%20fill%3D%22none%22%20stroke%3D%22%237dd3fc%22%20stroke-opacity%3D%220.7%22%20stroke-width%3D%224%22%20stroke-linecap%3D%22round%22%2F%3E%3C%2Fsvg%3E",
  },
  {
    id: 'tp',
    name: 'Twilight Princess',
    group: 'Zelda',
    accent: '#2dd4bf',
    accent2: '#f59e0b',
    bg: '#07090e',
    surface: '#11161f',
    glyph: 'T',
    emblemUri: "data:image/svg+xml;utf8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%20128%20128%22%3E%3Cdefs%3E%3ClinearGradient%20id%3D%22tw%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%220%22%20y2%3D%221%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%232dd4bf%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%230f766e%22%2F%3E%3C%2FlinearGradient%3E%3ClinearGradient%20id%3D%22gd%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%221%22%20y2%3D%221%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%23fde68a%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%23d97706%22%2F%3E%3C%2FlinearGradient%3E%3C%2Fdefs%3E%3Cpolygon%20points%3D%2264%2C10%2080%2C38%20104%2C22%2098%2C64%20114%2C82%2086%2C98%2064%2C118%2042%2C98%2014%2C82%2030%2C64%2024%2C22%2048%2C38%22%20fill%3D%22rgba%2815%2C23%2C42%2C0.7%29%22%20stroke%3D%22url%28%23tw%29%22%20stroke-width%3D%224%22%20stroke-linejoin%3D%22round%22%2F%3E%3Cpath%20d%3D%22M36%2044%20L52%2056%20L64%2030%20L76%2056%20L92%2044%22%20fill%3D%22none%22%20stroke%3D%22url%28%23gd%29%22%20stroke-width%3D%224%22%20stroke-linejoin%3D%22round%22%2F%3E%3Cpath%20d%3D%22M38%2078%20L64%2096%20L90%2078%22%20fill%3D%22none%22%20stroke%3D%22%232dd4bf%22%20stroke-width%3D%223.5%22%20stroke-linejoin%3D%22round%22%2F%3E%3Cpath%20d%3D%22M44%2066%20Q64%2050%2084%2066%20Q64%2082%2044%2066%20Z%22%20fill%3D%22%23090c14%22%20stroke%3D%22url%28%23gd%29%22%20stroke-width%3D%223.5%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2266%22%20r%3D%227%22%20fill%3D%22%23f59e0b%22%2F%3E%3Cpolygon%20points%3D%2264%2C61%2066.5%2C66%2064%2C71%2061.5%2C66%22%20fill%3D%22%23090c14%22%2F%3E%3Crect%20x%3D%2216%22%20y%3D%2238%22%20width%3D%227%22%20height%3D%227%22%20transform%3D%22rotate%2845%2019.5%2041.5%29%22%20fill%3D%22%232dd4bf%22%2F%3E%3Crect%20x%3D%22105%22%20y%3D%2238%22%20width%3D%227%22%20height%3D%227%22%20transform%3D%22rotate%2845%20108.5%2041.5%29%22%20fill%3D%22%232dd4bf%22%2F%3E%3C%2Fsvg%3E",
  },
  {
    id: 'rdr',
    name: 'Red Dead Frontier',
    group: 'Classic',
    accent: '#ef4444',
    accent2: '#f59e0b',
    bg: '#0d0707',
    surface: '#1a1010',
    glyph: 'R',
    emblemUri: "data:image/svg+xml;utf8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%20128%20128%22%3E%3Cdefs%3E%3ClinearGradient%20id%3D%22st%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%220.5%22%20y2%3D%221%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%23fde68a%22%2F%3E%3Cstop%20offset%3D%2250%25%22%20stop-color%3D%22%23d97706%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%23991b1b%22%2F%3E%3C%2FlinearGradient%3E%3C%2Fdefs%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2264%22%20r%3D%2252%22%20fill%3D%22none%22%20stroke%3D%22%23dc2626%22%20stroke-width%3D%224.5%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2264%22%20r%3D%2244%22%20fill%3D%22rgba%28220%2C38%2C38%2C0.08%29%22%20stroke%3D%22%23f59e0b%22%20stroke-opacity%3D%220.55%22%20stroke-width%3D%222%22%20stroke-dasharray%3D%226%205%22%2F%3E%3Cpolygon%20points%3D%2264%2C16%2076%2C47%20110%2C49%2083%2C70%2092%2C103%2064%2C84%2036%2C103%2045%2C70%2018%2C49%2052%2C47%22%20fill%3D%22url%28%23st%29%22%20stroke%3D%22%23fef3c7%22%20stroke-width%3D%222.5%22%20stroke-linejoin%3D%22round%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2216%22%20r%3D%224.5%22%20fill%3D%22%23fbbf24%22%2F%3E%3Ccircle%20cx%3D%22110%22%20cy%3D%2249%22%20r%3D%224.5%22%20fill%3D%22%23fbbf24%22%2F%3E%3Ccircle%20cx%3D%2292%22%20cy%3D%22103%22%20r%3D%224.5%22%20fill%3D%22%23fbbf24%22%2F%3E%3Ccircle%20cx%3D%2236%22%20cy%3D%22103%22%20r%3D%224.5%22%20fill%3D%22%23fbbf24%22%2F%3E%3Ccircle%20cx%3D%2218%22%20cy%3D%2249%22%20r%3D%224.5%22%20fill%3D%22%23fbbf24%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2264%22%20r%3D%2212%22%20fill%3D%22%23180d09%22%20stroke%3D%22%23f59e0b%22%20stroke-width%3D%222.5%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2264%22%20r%3D%224.5%22%20fill%3D%22%23ef4444%22%2F%3E%3C%2Fsvg%3E",
  },
  {
    id: 'crimson',
    name: 'Crimson Desert Pywel',
    group: 'Classic',
    accent: '#f43f5e',
    accent2: '#cbd5e1',
    bg: '#0c070a',
    surface: '#181016',
    glyph: 'C',
    emblemUri: "data:image/svg+xml;utf8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%20128%20128%22%3E%3Cdefs%3E%3ClinearGradient%20id%3D%22sh%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%221%22%20y2%3D%221%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%23334155%22%2F%3E%3Cstop%20offset%3D%2250%25%22%20stop-color%3D%22%230f172a%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%231e293b%22%2F%3E%3C%2FlinearGradient%3E%3ClinearGradient%20id%3D%22fl%22%20x1%3D%220%22%20y1%3D%221%22%20x2%3D%220%22%20y2%3D%220%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%239f1239%22%2F%3E%3Cstop%20offset%3D%2255%25%22%20stop-color%3D%22%23f43f5e%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%23fda4af%22%2F%3E%3C%2FlinearGradient%3E%3C%2Fdefs%3E%3Cpath%20d%3D%22M64%2010%20L108%2026%20L102%2074%20C98%2096%2064%20118%2064%20118%20C64%20118%2030%2096%2026%2074%20L20%2026%20Z%22%20fill%3D%22url%28%23sh%29%22%20stroke%3D%22%23cbd5e1%22%20stroke-width%3D%224%22%20stroke-linejoin%3D%22round%22%2F%3E%3Cpath%20d%3D%22M64%2018%20L99%2031%20L94%2072%20C91%2090%2064%20108%2064%20108%20C64%20108%2037%2090%2034%2072%20L29%2031%20Z%22%20fill%3D%22none%22%20stroke%3D%22%23f43f5e%22%20stroke-opacity%3D%220.7%22%20stroke-width%3D%222%22%2F%3E%3Cpath%20d%3D%22M64%2026%20L82%2062%20L64%2098%20L46%2062%20Z%22%20fill%3D%22url%28%23fl%29%22%2F%3E%3Cpath%20d%3D%22M64%2034%20L72%2062%20L64%2088%20L56%2062%20Z%22%20fill%3D%22%23fff1f2%22%20fill-opacity%3D%220.85%22%2F%3E%3Cline%20x1%3D%2264%22%20y1%3D%2222%22%20x2%3D%2264%22%20y2%3D%22104%22%20stroke%3D%22%23e2e8f0%22%20stroke-width%3D%222%22%2F%3E%3Ccircle%20cx%3D%2242%22%20cy%3D%2240%22%20r%3D%222.5%22%20fill%3D%22%23fb7185%22%2F%3E%3Ccircle%20cx%3D%2288%22%20cy%3D%2246%22%20r%3D%222.5%22%20fill%3D%22%23fb7185%22%2F%3E%3Ccircle%20cx%3D%2278%22%20cy%3D%2286%22%20r%3D%222%22%20fill%3D%22%23fda4af%22%2F%3E%3C%2Fsvg%3E",
  },
  {
    id: 'sunshine',
    name: 'Mario Sunshine Delfino',
    group: 'Classic',
    accent: '#22d3ee',
    accent2: '#facc15',
    bg: '#050b11',
    surface: '#0b1724',
    glyph: 'D',
    emblemUri: "data:image/svg+xml;utf8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%20128%20128%22%3E%3Cdefs%3E%3CradialGradient%20id%3D%22sn%22%20cx%3D%2245%25%22%20cy%3D%2240%25%22%20r%3D%2260%25%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%23fef9c3%22%2F%3E%3Cstop%20offset%3D%2255%25%22%20stop-color%3D%22%23facc15%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%23ea580c%22%2F%3E%3C%2FradialGradient%3E%3C%2Fdefs%3E%3Cg%20fill%3D%22%23facc15%22%20stroke%3D%22%23fde047%22%20stroke-width%3D%222%22%20stroke-linejoin%3D%22round%22%3E%3Cpolygon%20points%3D%2264%2C6%2074%2C30%2054%2C30%22%2F%3E%3Cpolygon%20points%3D%2264%2C122%2074%2C98%2054%2C98%22%2F%3E%3Cpolygon%20points%3D%226%2C64%2030%2C54%2030%2C74%22%2F%3E%3Cpolygon%20points%3D%22122%2C64%2098%2C54%2098%2C74%22%2F%3E%3Cpolygon%20points%3D%2222%2C22%2044%2C34%2034%2C44%22%2F%3E%3Cpolygon%20points%3D%22106%2C22%2094%2C44%2084%2C34%22%2F%3E%3Cpolygon%20points%3D%2222%2C106%2034%2C84%2044%2C94%22%2F%3E%3Cpolygon%20points%3D%22106%2C106%2084%2C94%2094%2C84%22%2F%3E%3C%2Fg%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2264%22%20r%3D%2235%22%20fill%3D%22none%22%20stroke%3D%22%2338bdf8%22%20stroke-opacity%3D%220.55%22%20stroke-width%3D%223.5%22%2F%3E%3Ccircle%20cx%3D%2264%22%20cy%3D%2264%22%20r%3D%2230%22%20fill%3D%22url%28%23sn%29%22%20stroke%3D%22%23fef08a%22%20stroke-width%3D%223%22%2F%3E%3Cellipse%20cx%3D%2253%22%20cy%3D%2260%22%20rx%3D%224.5%22%20ry%3D%229%22%20fill%3D%22%230f172a%22%2F%3E%3Cellipse%20cx%3D%2275%22%20cy%3D%2260%22%20rx%3D%224.5%22%20ry%3D%229%22%20fill%3D%22%230f172a%22%2F%3E%3Ccircle%20cx%3D%2251.5%22%20cy%3D%2256%22%20r%3D%222%22%20fill%3D%22%23ffffff%22%2F%3E%3Ccircle%20cx%3D%2273.5%22%20cy%3D%2256%22%20r%3D%222%22%20fill%3D%22%23ffffff%22%2F%3E%3C%2Fsvg%3E",
  },
];

export function applyGxTheme(theme: GxTheme): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  root.style.setProperty('--gx-accent', theme.accent);
  root.style.setProperty('--gx-accent2', theme.accent2);
  root.style.setProperty('--gx-bg', theme.bg);
  root.style.setProperty('--gx-surface', theme.surface);
  root.style.setProperty('--gx-accent-soft', `${theme.accent}20`);
}
