"""One CPU inference on one bounded PNG. stdin/stdout contain only the local IPC payload."""
import hashlib
import io
import json
import os
from pathlib import Path
import struct
import sys

MAX_BYTES = 10 * 1024 * 1024
MAX_PIXELS = 4_000_000

def decode_png(raw):
    if len(raw) < 33 or len(raw) > MAX_BYTES or raw[:8] != b'\x89PNG\r\n\x1a\n' or raw[12:16] != b'IHDR':
        raise ValueError('IMAGE_LIMIT_FORMAT')
    width, height = struct.unpack('>II', raw[16:24])
    if not width or not height or width * height > MAX_PIXELS:
        raise ValueError('IMAGE_PIXEL_LIMIT')
    from PIL import Image
    with Image.open(io.BytesIO(raw)) as image:
        if image.format != 'PNG' or image.size != (width,height) or getattr(image, 'n_frames', 1) != 1:
            raise ValueError('IMAGE_LIMIT_FORMAT')
        image.verify()
    with Image.open(io.BytesIO(raw)) as image:
        pixels = image.convert('RGB')
    return pixels, hashlib.sha256(raw).hexdigest()


# Keep the detector at its configured resolution. A dense printed page can be
# processed in full-width bands only when blank paper separates their contents.
BAND_PIXELS = 1_050_000
CONTEXT_ROWS = 96
MODEL_STRIDE = 32


def isolated_margin_rule(pixels, occupied_columns):
    # Only an uninterrupted, single-pixel gray rule with a gap on both sides
    # qualifies. Content in the page interior never participates in this exception.
    width, height = pixels.size
    margin = min(64, width // 20)
    clearance = 4
    matches = []
    for x in (*range(clearance, margin), *range(width - margin, width - clearance)):
        red, green, blue = pixels.getpixel((x, 0))
        if red != green or red != blue or not 192 <= red <= 248:
            continue
        if any(occupied_columns[x-clearance:x]) or any(occupied_columns[x+1:x+1+clearance]):
            continue
        with pixels.crop((x, 0, x+1, height)) as column:
            if column.getextrema() == ((red, red),) * 3:
                matches.append(x)
    return matches[0] if len(matches) == 1 else None


def paper_bands(pixels):
    width, height = pixels.size
    target = BAND_PIXELS // width // MODEL_STRIDE * MODEL_STRIDE
    if width * height < 2 * BAND_PIXELS or target < 256 or height < 2 * target:
        return [(0, height)]

    from PIL import ImageChops
    with ImageChops.invert(pixels) as nonwhite:
        occupied_columns, occupied = nonwhite.getprojection()
        if all(occupied):
            margin_rule = isolated_margin_rule(pixels, occupied_columns)
            if margin_rule is not None:
                # Ignore this column only in the whitespace projection. Inference,
                # full-page fallback and original-image locations use unmodified pixels.
                nonwhite.paste((0, 0, 0), (margin_rule, 0, margin_rule + 1, height))
                _, occupied = nonwhite.getprojection()
    gaps = []
    first = None
    for y, ink in enumerate(occupied):
        if not ink:
            if first is None:
                first = y
        elif first is not None:
            if first and y - first >= 24:
                gaps.append((first + y) // 2)
            first = None
    cuts = [0]
    while height - cuts[-1] > target * 3 // 2:
        desired = cuts[-1] + target
        options = [y for y in gaps if abs(y - desired) <= target // 3]
        if not options:
            return [(0, height)]
        cuts.append(min(options, key=lambda point: abs(point - desired)))
    return list(zip(cuts, cuts[1:] + [height]))


def read_boxes(pixels, model, predict, bands):
    width, height = pixels.size
    boxes = []
    for top, bottom in bands:
        start = max(0, (top - CONTEXT_ROWS) // MODEL_STRIDE * MODEL_STRIDE)
        end = min(height, (bottom + CONTEXT_ROWS + MODEL_STRIDE - 1) // MODEL_STRIDE * MODEL_STRIDE)
        if start == 0 and end == height:
            raw = predict(pixels, model)['raw']
        else:
            with pixels.crop((0, start, width, end)) as band:
                raw = predict(band, model)['raw']
        for text, score, polygon in zip(raw['rec_texts'], raw['rec_scores'], raw['rec_polys'], strict=True):
            if not polygon or len(text) > 4096:
                raise ValueError('OCR_LIMIT')
            x, y = zip(*[(int(a), int(b) + start) for a, b in polygon])
            left, right = max(0, min(x)), min(width, max(x) + 1)
            upper, lower = max(start, min(y)), min(end, max(y) + 1)
            if left >= right or upper >= lower:
                raise ValueError('OCR_REGION')
            # Boxes include a recognition margin. If only that white margin
            # crosses a gutter, attribute the untouched rectangle to its ink.
            # Ink on both sides makes a cut unsafe: retry the full page once.
            if lower <= top or upper >= bottom:
                continue
            skip = False
            for boundary in (top, bottom):
                if not upper < boundary < lower:
                    continue
                with pixels.crop((left, upper, right, boundary)) as above:
                    ink_above = above.getextrema() != ((255, 255),) * 3
                with pixels.crop((left, boundary, right, lower)) as below:
                    ink_below = below.getextrema() != ((255, 255),) * 3
                if ink_above == ink_below:
                    return None
                if (boundary == top and ink_above) or (boundary == bottom and ink_below):
                    skip = True
            if skip:
                continue
            if len(boxes) >= 1000:
                raise ValueError('OCR_LIMIT')
            boxes.append({'text': text, 'score': score,
                          'rect': [str(v) for v in (left, upper, right, lower)]})
    return boxes


def recognize(pixels, digest, resources):
    width, height = pixels.size
    manifest = json.loads((resources / 'models-manifest.json').read_bytes())
    config = {}
    for stage in ('det', 'rec'):
        directory = resources / 'models' / stage
        for filename in ('inference.pdiparams','inference.json','inference.yml'):
            suffix = f'/models/{stage}/{filename}'
            entry, = [a for a in manifest['assets'] if a['path'].endswith(suffix)]
            with (directory/filename).open('rb') as stream:
                if hashlib.file_digest(stream,'sha256').hexdigest() != entry['actual_sha256']:
                    raise ValueError('OCR_MODEL_IDENTITY')
        config[stage] = str(directory)
    from paddle_worker import initialize, predict
    # The single-page CPU worker exits after this image. Small pages do not
    # need the runtime's default large initial allocation. The pool may grow.
    if width * height <= BAND_PIXELS:
        os.environ['FLAGS_initial_cpu_memory_in_mb'] = '64'
    bands = paper_bands(pixels)
    model = initialize(config, recognition_batch_size=1)
    boxes = read_boxes(pixels, model, predict, bands)
    if boxes is None:
        boxes = read_boxes(pixels, model, predict, [(0, height)])
    return {'format':'DEVICE-SCREEN/1','engine':'PADDLEOCR','sha256':digest,'dimensions':[str(width),str(height)],'boxes':boxes}

def main():
    resources=Path(__file__).resolve().parent
    os.environ['PADDLE_PDX_DISABLE_MODEL_SOURCE_CHECK']='True'
    # Paddle and native libraries may write startup diagnostics to either fd.
    # Never mix those bytes with the response or save their contents in application logs.
    out=os.dup(1)
    try:
        with open(os.devnull,'wb') as sink:
            os.dup2(sink.fileno(),1);os.dup2(sink.fileno(),2)
            pixels, digest = decode_png(sys.stdin.buffer.read(MAX_BYTES+1))
            # Release compressed input and ancillary metadata before allocating the model.
            with pixels:
                result=recognize(pixels,digest,resources)
        with os.fdopen(out,'wb',closefd=False) as stream:
            stream.write(json.dumps(result,ensure_ascii=False,allow_nan=False).encode())
    except Exception as exc:
        allowed={'IMAGE_LIMIT_FORMAT','IMAGE_PIXEL_LIMIT','OCR_MODEL_IDENTITY','OCR_LIMIT','OCR_REGION'}
        code = str(exc) if isinstance(exc,ValueError) and str(exc) in allowed else 'OCR_UNAVAILABLE'
        os.write(out,json.dumps({'error':code}).encode())
        return 1
    finally: os.close(out)
    return 0

if __name__=='__main__':
    sys.exit(main())
