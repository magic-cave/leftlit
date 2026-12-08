// PROTOTYPE: the current screen and the redrawn one side by side, each in its real window size, on the same fixed data.
import { useState } from 'react';
import type { Mode, Variant } from './variant';
import './prototype.css';

type ScreenKey = 'popover' | 'table' | 'settings';

type Screen = { label: string; search: string; size: [number, number]; variants: Variant[]; notes: [string, string][] };

const POPOVER_FULL_HEIGHT = 1800;

const SCREENS: Record<ScreenKey, Screen> = {
  popover: {
    label: '팝오버',
    search: '',
    size: [380, 480],
    variants: ['a', 'b'],
    notes: [
      ['위계 3층', 'Host 이름(16px 굵게) → 묶음 제목(옅은 바탕 띠 + 12px 굵은 글자 + 개수) → 서버 행(14px 들여 쓴 점 + 13px 보통 굵기). 지금은 셋이 같은 왼쪽 선에 비슷한 굵기로 놓여 있음'],
      ['서버 한 행', '3~4줄(이름·PID / 메모리·CPU·가동 시간 / 폴더 / 명령줄) → 한 줄(이름 · 포트 · 메모리). 나머지는 행을 누르면 펼쳐짐'],
      ['행 동작', '늘 보이는 글자 버튼(로그·다시 시작·복사·끄기) → 포인터를 올린 행에만 아이콘. 펼친 행에는 작은 버튼으로 다시 나옴'],
      ['색', '상태 칩 + 파란 포트 칩 → 행 앞의 작은 점 하나(요약 막대와 같은 색: Preset 초록, 남은 서버 검정, 중복 노랑, 꺼짐은 빈 점, 종료됨 빨강). 켜는 중·종료됨·중복 N만 이름 옆에 작은 글자로 적음'],
      ['중복 묶음', '회색 상자 + 노란 띠 + 행 셋이 늘 펼쳐짐 → 다른 서버와 같은 한 줄("docs-site · 중복 3 · 합계 메모리"). 누르면 셋이 가동 시간으로 펼쳐지고 "최근 것만 남기기"가 나옴'],
      ['맨 위 요약', '제목 줄 삭제. Host 섹션 안의 검은 전체 폭 버튼 → 요약 오른쪽 "중복 N개 정리 · 확보 메모리"'],
      ['Host 제목 줄', 'Agent 버전·OS 표기 → 서버 수 · 메모리. 노란 배너 → 이름 옆 경고 아이콘(올리면 설명, 누르면 설정)'],
      ['맨 아래', '체크박스 + 글자 버튼 셋 → "크게 보기" + 설정 아이콘 + … 메뉴(모두 보기, 종료)'],
      ['B만 다른 점', 'Host를 이어 붙이지 않고 탭으로 나눠 한 번에 한 Host만 보임. 스크롤이 거의 없어짐'],
    ],
  },
  table: {
    label: '크게 보기 창',
    search: 'window=table',
    size: [1120, 680],
    variants: ['a'],
    notes: [
      ['종류 표시', '이름 아래 전체 폭 색 칩(행 높이 2줄) → 별도 좁은 열의 점 + 글자(행 높이 1줄)'],
      ['명령줄 열', '2~3글자만 보이고 잘림 → 남는 폭을 다 씀'],
      ['작업 폴더 열', '삭제. 이름이 곧 폴더 이름이라 겹침. 전체 경로는 이름에 포인터를 올리면 보임'],
      ['왼쪽 열', '240px, 항목마다 2줄 → 188px, 항목마다 1줄(이름 + 서버 수 / 상태)'],
      ['끄기 버튼', '늘 보이는 빨간 "체크한 0개 끄기" → 체크했을 때만 나타남'],
      ['머리 줄', '오른쪽 "팝오버로 돌아가기" 버튼 → 왼쪽 ← 아이콘 + 제목 + 보이는 서버 수 · 메모리'],
      ['숫자 열', '자릿수를 맞춰 오른쪽 정렬, 머리글은 작은 회색 글자'],
    ],
  },
  settings: {
    label: '설정 창',
    search: 'window=settings',
    size: [720, 620],
    variants: ['a'],
    notes: [
      ['행 동작', '글자 버튼 둘씩(Agent 다시 설치·빼기 / 편집·삭제) → 행 끝 … 메뉴 하나'],
      ['경고', 'Host 행 안에 끼인 노란 배너 → 그 행 바로 아래 전체 폭 한 줄'],
      ['묶음', '선 없는 목록 → 섹션마다 테두리 상자 하나, 행 높이 통일'],
      ['추가 버튼', '섹션 설명 옆 회색 버튼 → 섹션 제목 줄 오른쪽 "+ 추가"'],
    ],
  },
};

const src = (screen: Screen, variant: Variant, mode: Mode) => {
  const query = new URLSearchParams(screen.search);
  query.set('variant', variant);
  if (mode !== 'system') query.set('mode', mode);
  return `/?${query.toString()}`;
};

const Segmented = <Value extends string>({ value, options, onChange }: { value: Value; options: [Value, string][]; onChange: (value: Value) => void }) => (
  <span className="cmp-seg">
    {options.map(([option, label]) => (
      <button key={option} type="button" aria-pressed={option === value} onClick={() => onChange(option)}>
        <span>{label}</span>
      </button>
    ))}
  </span>
);

export const Compare = () => {
  const [screenKey, setScreenKey] = useState<ScreenKey>('popover');
  const [mode, setMode] = useState<Mode>('light');
  const [isFullHeight, setIsFullHeight] = useState(false);
  const screen = SCREENS[screenKey];
  const [width, baseHeight] = screen.size;
  const height = screenKey === 'popover' && isFullHeight ? POPOVER_FULL_HEIGHT : baseHeight;

  const frame = (variant: Variant, title: string, hint: string) => (
    <div className="cmp-col" key={`${screenKey}-${variant}-${mode}`}>
      <h2>
        {title}
        <small>{hint}</small>
      </h2>
      <iframe className="cmp-frame" title={title} name={`variant-${variant}`} src={src(screen, variant, mode)} width={width} height={height} />
    </div>
  );

  return (
    <div className="cmp" data-mode={mode}>
      <div className="cmp-bar">
        <h1>Leftlit 화면 구성 — 지금 / 바꾼 뒤</h1>
        <Segmented
          value={screenKey}
          options={[
            ['popover', SCREENS.popover.label],
            ['table', SCREENS.table.label],
            ['settings', SCREENS.settings.label],
          ]}
          onChange={setScreenKey}
        />
        <Segmented
          value={mode}
          options={[
            ['light', '밝게'],
            ['dark', '어둡게'],
          ]}
          onChange={setMode}
        />
        {screenKey === 'popover' && (
          <Segmented
            value={isFullHeight ? 'full' : 'real'}
            options={[
              ['real', '실제 크기 480px'],
              ['full', '끝까지 펼침'],
            ]}
            onChange={(value) => setIsFullHeight(value === 'full')}
          />
        )}
      </div>
      <div className="cmp-stage">
        {frame('asis', '지금', `${width}×${baseHeight}`)}
        {screen.variants.map((variant) =>
          frame(variant, screen.variants.length > 1 ? `바꾼 뒤 ${variant.toUpperCase()}` : '바꾼 뒤', variant === 'b' ? 'Host를 탭으로 나눔' : `${width}×${baseHeight}`),
        )}
        <div className="cmp-notes">
          <h2>바뀐 점 (지금 → 바꾼 뒤)</h2>
          <ol>
            {screen.notes.map(([subject, change]) => (
              <li key={subject}>
                <b>{subject}</b> — {change}
              </li>
            ))}
          </ol>
        </div>
      </div>
    </div>
  );
};
