# Novelviewer

**노벨피아(`novelpia.com`) 전용 초경량 데스크톱 뷰어** (Windows / Linux / macOS `x86_64`).
노벨피아의 반응형 웹 UI를 그대로 사용하면서, 크롬 웹 앱(PWA/`--app`) 대비 **RAM과 CPU 사용량을 최소화**하는 데만 집중해 설계했습니다.

## 지원 플랫폼 및 엔진
| 플랫폼 | 네이티브 엔진 | 설정/데이터 저장 경로 |
| --- | --- | --- |
| **Windows (x64)** | Win32 + Microsoft Edge WebView2 (`src/win_app.rs`) | `%LOCALAPPDATA%\Novelviewer\` |
| **Linux (x86_64)** | GTK3 + WebKitGTK 4.1 (`src/linux_app.rs`) | `~/.config/novelviewer/` |
| **macOS (x86_64)** | Cocoa + Apple WKWebView (`src/macos_app.rs`, macOS 10.15+) | `~/Library/Application Support/Novelviewer/` |

## 실측 벤치마크 (Windows 11, Celeron N4120 / 8 GB RAM)
동일 조건(`https://novelpia.com`, 창 크기 `1120×820`, 15초 안정화, 전체 프로세스 트리 합산):

| 대상 | 프로세스 수 | Private RAM | Chrome 대비 | Working Set | Chrome 대비 | 초기 누적 CPU |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| **Chrome Web App** (`--app`) | 13 | 485.6 MB | 기준 (0%) | 885.1 MB | 기준 (0%) | 29.61초 |
| **Novelviewer (기본: No GPU)** | 7 | **253.7 MB** | **-47.8%** | **541.5 MB** | **-38.8%** | **18.80초** |
| **Novelviewer (이미지 차단)** | 7 | **232.8 MB** | **-52.1%** | **519.5 MB** | **-41.3%** | **15.75초** |

## 실행 파일
- `dist\novelviewer.exe` (~335 KB) + `dist\WebView2Loader.dll` (`x64`, 137 KB)
- Windows 11 기본 탑재 Microsoft Edge WebView2 런타임을 사용합니다.
- 로그인 쿠키 및 설정은 `%LOCALAPPDATA%\Novelviewer\`에 저장됩니다.

## 적용된 RAM · CPU 최적화
1. **초경량 순수 Win32 호스트**: 크롬 브라우저 셸(확장, 동기화, 비밀번호 관리자, Safe Browsing, 백그라운드 서비스, 업데이트 체크 등)과 추가 UI 크롬을 전면 제거했습니다.
2. **WebView2 저메모리·저CPU 엔진 설정**:
   - `MemoryUsageTargetLevel::LOW` 공식 API 적용
   - `--disable-gpu --disable-gpu-compositing` 기본 적용 (저전력 PC에서 GPU 프로세스 RAM ~80 MB 및 셰이더 컴파일 CPU 대폭 절감; `Ctrl+Shift+G` 또는 `--enable-gpu`로 복원 가능)
   - `BackForwardCache` 비활성화 (연속 화수 이동 시 이전 회차 페이지가 RAM에 누적되는 현상 차단)
   - `--renderer-process-limit=1` (단일 렌더러 프로세스 강제)
   - V8 `--max-old-space-size=128 --optimize-for-size` 및 디스크/미디어 캐시 상한 축소
3. **노벨피아 맞춤 네트워크 레벨 광고·트래커 차단** (`src/filter.rs`):
   - Google Ads/GTM/Analytics, Facebook Pixel, Kakao Pixel/AdFit, Naver Analytics, Cueknow, AD4989, CreativeCDN(RTB House), APTracker, Google Translate 위젯 등을 다운로드·파싱 전에 `204 No Content`로 차단합니다.
   - 노벨피아 본체 및 소셜 로그인(카카오/네이버/구글/애플)·Cloudflare 보안 검증 도메인은 허용 목록으로 보호합니다.
4. **DOM/최소화 최적화**:
   - CSS `animation` / `transition` / `backdrop-filter` 제거 및 이미지 `loading="lazy" decoding="async"` 적용 (`src/inject_js.rs`)
   - 창 최소화 시 `TrySuspend()` + Job Object에 속한 **모든 자식 `msedgewebview2.exe` 프로세스 Working Set 일괄 정리**
   - 앱 종료 시 Windows Job Object로 모든 자식 프로세스를 즉시 정리해 잔여 프로세스를 남기지 않습니다.

## 단축키 (무장식 순수 창)
| 단축키 | 동작 |
| --- | --- |
| `Ctrl + Shift + I` | **이미지/GIF 차단 모드** 토글 후 새로고침 (텍스트 위주 감상 시 RAM·CPU 추가 절감) |
| `Ctrl + Shift + M` | 수동 메모리 즉시 정리 (`LOW` 재적용 + 전체 프로세스 트리 Working Set 정리) |
| `Ctrl + Shift + G` | GPU 가속 사용 여부(`--disable-gpu`) 토글 (다음 실행부터 적용) |
| `Ctrl + Shift + H` | 노벨피아 홈(`https://novelpia.com`) 이동 |
| `F11` | 테두리 없는 전체화면 토글 |
| `Alt + ←` / `Alt + →` | 뒤로 / 앞으로 |
| `F5` / `Ctrl + R` | 새로고침 |
| `Ctrl + +` / `-` / `0` | 화면 확대 / 축소 / 기본 배율 |

## CLI 옵션 및 디버그/벤치마크
설정 파일 경로: `%LOCALAPPDATA%\Novelviewer\novelviewer.ini`

```powershell
# 기본 실행 (No GPU, RAM + CPU 동시 최적화)
.\dist\novelviewer.exe

# 디버그 로그 활성화 (%LOCALAPPDATA%\Novelviewer\debug.log에 차단/제3자/Suspend 기록)
.\dist\novelviewer.exe --debug

# 이미지/GIF 차단 상태로 실행
.\dist\novelviewer.exe --block-images

# GPU 가속 켜고 실행
.\dist\novelviewer.exe --enable-gpu

# Chrome 웹 앱 vs Novelviewer 자동 RAM/CPU 비교 벤치마크
.\scripts\benchmark.ps1

# 현재 실행 중인 Novelviewer / Chrome 실시간 RAM 확인
.\scripts\measure-ram.ps1
```

## 소스에서 빌드하기

### 1. Windows 로컬 빌드
Windows 10/11 환경에서 Rust 툴체인(`rustup`)과 Microsoft C++ Build Tools(또는 MinGW)가 설치되어 있으면 바로 빌드할 수 있습니다.

```powershell
cargo test --locked
cargo build --release --locked
```

빌드 산출물은 `target\release\novelviewer.exe`에 생성됩니다. (동적 로더 구성 시 `target\release\build\webview2-com-sys*\out\x64\WebView2Loader.dll`을 같은 폴더에 배치)

### 2. Linux (`x86_64`) 로컬 빌드
Debian / Ubuntu 계열 기준으로 GTK3 및 WebKitGTK 4.1 개발 패키지가 필요합니다.

```bash
sudo apt-get update && sudo apt-get install -y pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev
cargo test --locked
cargo build --release --locked
```

빌드 산출물: `target/release/novelviewer`

### 3. macOS (`x86_64`) 빌드
Intel Mac 또는 Apple Silicon Mac(Xcode Command Line Tools 설치 필요)에서 `x86_64-apple-darwin` 타깃으로 빌드합니다.

```bash
rustup target add x86_64-apple-darwin
MACOSX_DEPLOYMENT_TARGET=10.15 cargo build --release --locked --target x86_64-apple-darwin
```

빌드 산출물: `target/x86_64-apple-darwin/release/novelviewer` (GitHub Actions CI가 `Novelviewer.app` 번들까지 자동 패키징합니다.)

### 4. 원격 Linux 서버에서 Windows `.exe` 크로스 빌드
원격 Linux 서버에 `mingw-w64`와 `rustup target add x86_64-pc-windows-gnu`가 준비되어 있다면 `scripts/build-env.example.json`을 `scripts/build-env.json`으로 복사해 접속 정보를 입력한 뒤 실행합니다.

```powershell
Copy-Item scripts\build-env.example.json scripts\build-env.json
.\scripts\build-remote.ps1
```

## 라이선스
[MIT License](LICENSE)

