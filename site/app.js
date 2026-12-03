const releaseApi = 'https://api.github.com/repos/smacket-dev/WinBox/releases';

async function showWindowsDownload() {
  try {
    const response = await fetch(releaseApi);
    if (!response.ok) return;

    const releases = await response.json();
    const candidates = releases
      .filter((release) => !release.draft)
      .map((release) => ({
        release,
        zip: release.assets.find((asset) =>
          /^WinBox-.+-windows-x64\.zip$/i.test(asset.name) &&
          asset.browser_download_url.startsWith('https://github.com/smacket-dev/WinBox/releases/download/')
        ),
      }))
      .filter(({ zip }) => zip);
    const current = candidates.find(({ release }) => !release.prerelease) ?? candidates[0];
    if (!current) return;

    const button = document.querySelector('[data-download]');
    button.href = current.zip.browser_download_url;
    button.textContent = 'Download for Windows';
    document.getElementById('release-label').textContent =
      current.release.tag_name + (current.release.prerelease ? ' · Prerelease' : ' · Stable') + ' · Windows x64';
  } catch {
    // Keep the build instructions link when no Windows release is available.
  }
}

const copyButton = document.querySelector('[data-copy]');
if (navigator.clipboard?.writeText) {
  const copyStatus = document.getElementById('copy-status');
  let resetCopyLabel;

  copyButton.hidden = false;
  copyButton.addEventListener('click', async () => {
    const commands = document.getElementById(copyButton.dataset.copy);
    let message;

    try {
      await navigator.clipboard.writeText(commands.textContent);
      message = 'Copied';
    } catch {
      message = 'Copy failed';
    }

    clearTimeout(resetCopyLabel);
    copyButton.textContent = message;
    copyStatus.textContent = message;
    resetCopyLabel = setTimeout(() => {
      copyButton.textContent = 'Copy';
      copyStatus.textContent = '';
    }, 2200);
  });
}

function drawPipeline() {
  const canvas = document.getElementById('pipeline-art');
  const ctx = canvas?.getContext('2d');
  if (!ctx) return;

  const pixelRatio = Math.min(window.devicePixelRatio || 1, 2);
  canvas.width = 620 * pixelRatio;
  canvas.height = 430 * pixelRatio;
  ctx.scale(pixelRatio, pixelRatio);

  function point(u, v, elevation) {
    return [288 + (u - v) * .93, elevation + (u + v) * .43];
  }

  function path(points, stroke, fill) {
    ctx.beginPath();
    ctx.moveTo(...points[0]);
    for (const position of points.slice(1)) ctx.lineTo(...position);
    if (fill) {
      ctx.closePath();
      ctx.fillStyle = fill;
      ctx.fill();
    }
    ctx.strokeStyle = stroke;
    ctx.stroke();
  }

  function tile(u, v, width, height, elevation, stroke, fill) {
    path([
      point(u, v, elevation),
      point(u + width, v, elevation),
      point(u + width, v + height, elevation),
      point(u, v + height, elevation),
      point(u, v, elevation),
    ], stroke, fill);
  }

  function trace(coordinates, elevation, color) {
    path(coordinates.map(([u, v]) => point(u, v, elevation)), color);
  }

  function node(position, color) {
    ctx.beginPath();
    ctx.arc(...position, 3, 0, Math.PI * 2);
    ctx.fillStyle = color;
    ctx.fill();
  }

  const base = 227;
  const middle = 154;
  const top = 79;
  const blue = '#6bdcff';
  const lime = '#c8f66c';
  ctx.lineJoin = 'round';

  tile(-22, -22, 273, 213, base + 26, '#587bad50', '#0e1a3480');
  tile(0, 0, 225, 165, base + 12, '#496da3', '#18294c');
  tile(0, 0, 225, 165, base, '#769bda', '#20365c');

  for (let u = 12; u < 222; u += 18) {
    trace([[u, 0], [u, 165]], base, '#6bdcff2b');
  }
  for (let v = 12; v < 162; v += 18) {
    trace([[0, v], [225, v]], base, '#6bdcff2b');
  }
  for (let u = 6; u < 218; u += 10) {
    path([point(u, 165, base + 1), point(u, 165, base + 8)], '#6a9ad4');
  }

  ctx.setLineDash([4, 6]);
  for (const [u, v] of [[13, 13], [211, 13], [211, 152], [13, 152]]) {
    path([point(u, v, top), point(u, v, base)], '#92bdf180');
  }
  ctx.setLineDash([]);

  tile(0, 0, 225, 165, middle, '#71a6dd', '#182a4ce8');
  for (let u = 12; u < 216; u += 17) {
    for (let v = 12; v < 156; v += 17) {
      const active = (u * 7 + v * 11) % 13 < 4;
      tile(u, v, 11, 11, middle, active ? '#6bdcff90' : '#5b8ac76b', active ? '#4b79b4' : '#243a60');
    }
  }

  tile(0, 0, 225, 165, top + 6, '#466698', '#121e37');
  tile(0, 0, 225, 165, top, '#aecbff', '#223a60');
  tile(59, 44, 105, 78, top, '#6bdcff9e', '#263e69');
  tile(72, 55, 80, 56, top, blue, '#355888');
  tile(84, 65, 56, 36, top, '#ccedff', '#4e80aa');

  for (let offset = 0; offset < 5; offset++) {
    const u = 83 + offset * 14;
    trace([[u, 51], [u, 35], [u - 14, 20], [u - 14, 12]], top, '#8bdcfd');
    trace([[u, 116], [u, 131], [u + 12, 144], [u + 33, 144]], top, '#76a4df');
    node(point(u - 14, 12, top), lime);
    node(point(u + 33, 144, top), blue);
  }
  for (let offset = 0; offset < 4; offset++) {
    const v = 62 + offset * 13;
    trace([[64, v], [46, v], [28, v + 12], [11, v + 12]], top, '#8bdcfd');
    trace([[158, v], [183, v], [195, v - 11], [212, v - 11]], top, '#80b4e9');
    node(point(11, v + 12, top), blue);
    node(point(212, v - 11, top), blue);
  }

  const inputTrace = [[124, 55], [196, 55], [268, 93]];
  path(inputTrace, '#c8f66ca0');
  node(inputTrace.at(-1), lime);

  const outputTrace = [[493, 337], [460, 337], [428, 307]];
  path(outputTrace, '#6bdcffa0');
  node(outputTrace.at(-1), blue);
}

drawPipeline();
showWindowsDownload();
