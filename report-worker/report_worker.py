"""Offline report reader. Input is the bytes selected in the native file picker; the result is an unconfirmed draft."""
import hashlib
import io
import json
import math
import os
import sys
import warnings
from contextlib import closing
from pathlib import Path

HERE=Path(__file__).resolve().parent
sys.path.insert(0,str(HERE))
from report_fields import Word, parse_page
from report_marks import locate_ink
from report_optics import ExposureMap
from dataclasses import replace

MAX_BYTES=10*1024*1024
MAX_PAGES=32
MAX_PIXELS=48_000_000
MAX_BLOCKS=2500
MAX_ROWS=256
MODEL=None


class Refusal(ValueError):
    pass


def pdf_words(page):
    width,height=page.get_size()
    if page.get_rotation() or page.get_bbox()[:2]!=(0,0):
        return []
    words=[]
    import pypdfium2.raw as raw
    with closing(page.get_textpage()) as tp:
        count=tp.count_chars()
        if count>100_000:
            raise Refusal("REPORT_TEXT_LIMIT")
        text=[]
        box=None
        def flush():
            nonlocal text,box
            if box is not None and text:
                words.append(Word("".join(text),tuple(box),1.0,"TEXT"))
            text=[]
            box=None
        for idx in range(count):
            cp=raw.FPDFText_GetUnicode(tp,idx)
            char=chr(cp) if 0 < cp <= 0x10ffff and not 0xd800 <= cp <= 0xdfff else ""
            if not char or char.isspace() or any(ord(c)<32 for c in char):
                flush()
                continue
            left,bottom,right,top=tp.get_charbox(idx)
            x1,y1,x2,y2=left/width,1-top/height,right/width,1-bottom/height
            if box and (x1-box[2]>.012 or x1<box[0]-.002 or abs((y1+y2-box[1]-box[3])/2)>.014):
                flush()
            if box:
                box=[min(x1,box[0]),min(y1,box[1]),max(x2,box[2]),max(y2,box[3])]
            else:
                box=[x1,y1,x2,y2]
            text.append(char)
        flush()
    return words


def ocr_words(image,model_root,unmasked=None):
    global MODEL
    from paddle_worker import initialize,predict
    from report_units import read_unit
    if MODEL is None:
        if not all((model_root/k/"inference.pdiparams").is_file() for k in ("det","rec")):
            raise Refusal("REPORT_MODEL_UNAVAILABLE")
        MODEL=initialize({k:str(model_root/k) for k in ("det","rec")},recognition_batch_size=4)
    original=image.convert("RGB")
    scaled=original.copy()
    scaled.thumbnail((2600,2600))
    w,h=scaled.size
    raw=predict(scaled,MODEL)["raw"]
    exposure=ExposureMap(unmasked if unmasked is not None else original)
    words=[]
    for s,score,points in zip(raw["rec_texts"],raw["rec_scores"],raw["rec_polys"]):
        if not s.strip():
            continue
        xs,ys=zip(*[(float(x)/w,float(y)/h) for x,y in points])
        word=Word(s.strip(),(min(xs),min(ys),max(xs),max(ys)),float(score),"OCR")
        word=read_unit(word,original,MODEL.paddlex_pipeline.text_rec_model)
        if exposure.can_hide_ink(word.box):
            word=replace(word,occluded=True)
        words.append(word)
    return words


def read_scan_cells(image, suspect, ordered, row, panel_end):
    """Re-read crossed columns from their own ink. An indistinct separation stays for human review."""
    import cv2
    import numpy as np
    from PIL import Image, ImageOps

    keys = [key for key, _ in ordered]
    if MODEL is None or not suspect.issubset(keys):
        return None
    width, height = image.size
    top = max(0, int(min(w.box[1] for w in row)*height)-2)
    bottom = min(height, math.ceil(max(w.box[3] for w in row)*height)+2)
    left = max(0, int(min(w.box[0] for w in row)*width)-2)
    right = min(int(panel_end*width), math.ceil(max(w.box[2] for w in row)*width)+2)
    if right-left < 4 or bottom-top < 4:
        return None
    strip = image.crop((left,top,right,bottom)).convert("L")
    _, ink = cv2.threshold(np.asarray(strip),0,255,cv2.THRESH_BINARY_INV | cv2.THRESH_OTSU)
    occupied = np.any(ink,axis=0)
    cuts = {0:0, len(keys):right-left}
    needed = {index for index, key in enumerate(keys) if key in suspect}
    for index in sorted(needed | {i+1 for i in needed}):
        if index in cuts:
            continue
        previous, anchor = ordered[index-1][1], ordered[index][1]
        center = (anchor-min(.008,(anchor-previous)*.12))*width-left
        radius = max(4,round(min(.018,(anchor-previous)*.24)*width))
        padding = max(2,round((bottom-top)*.06))
        possible = (x for x in range(max(padding,int(center-radius)), min(right-left-padding,int(center+radius)+1))
                    if not occupied[x-padding:x+padding+1].any())
        cut = min(possible, key=lambda x: abs(x-center), default=None)
        if cut is None:
            return None
        cuts[index] = cut
    areas, variants = [], []
    for index in sorted(needed):
        x1, x2 = cuts[index], cuts[index+1]
        if x2 <= x1:
            return None
        yy, xx = np.nonzero(ink[:, x1:x2])
        if len(xx) < 3:
            return None
        first, last = x1 + int(xx.min()), x1 + int(xx.max()) + 1
        high, low = int(yy.min()), int(yy.max()) + 1
        area = strip.crop((first,high,last,low))
        area = ImageOps.expand(area, border=max(2,round(area.height*.12)), fill=255)
        for size in (32,48):
            patch = area.resize((max(1,round(size*area.width/area.height)),size),Image.Resampling.LANCZOS)
            variants.append(np.asarray(patch.convert("RGB")))
        areas.append((keys[index], ((left+first)/width,(top+high)/height,(left+last)/width,(top+low)/height)))
    readings = list(MODEL.paddlex_pipeline.text_rec_model(variants))
    if len(readings) != len(variants):
        return None
    source = "".join("".join(w.text.split()) for w in row).casefold()
    recovered = {}
    for i, (key, box) in enumerate(areas):
        a,b = readings[2*i:2*i+2]
        word = a["rec_text"].strip()
        score = min(float(a["rec_score"]),float(b["rec_score"]))
        if not word or word != b["rec_text"].strip() or score < .93 or "".join(word.split()).casefold() not in source:
            return None
        recovered[key] = Word(word,box,score,"OCR")
    return recovered


def render_page(page,edge):
    w,h=page.get_size()
    if min(w,h)<=0 or not math.isfinite(w+h):
        raise Refusal("REPORT_PAGE_INVALID")
    scale=min(edge/max(w,h),3)
    with closing(page.render(scale=scale)) as bitmap:
        return bitmap.to_pil().convert("RGB").copy()


def media_type(data):
    if data.startswith(b"%PDF-"):
        return "application/pdf"
    if data.startswith(b"\x89PNG\r\n\x1a\n"):
        return "image/png"
    if data.startswith(b"\xff\xd8\xff"):
        return "image/jpeg"
    if len(data)>=16 and data[4:8]==b"ftyp":
        size=int.from_bytes(data[:4],"big")
        if 16<=size<=len(data) and size%4==0:
            brands=[data[8:12],*(data[i:i+4] for i in range(16,size,4))]
            if any(b in (b"heic",b"heix",b"hevc",b"hevx") for b in brands):
                return "image/heic"
    raise Refusal("REPORT_FORMAT_UNSUPPORTED")


def photo(data,media,models):
    from PIL import Image,ImageOps
    if media=="image/heic":
        from heic_reader import primary_rgb
        return primary_rgb(data,models.parent,MAX_PIXELS)
    with warnings.catch_warnings():
        warnings.simplefilter("error",Image.DecompressionBombWarning)
        with Image.open(io.BytesIO(data)) as im:
            if im.format not in ("JPEG","PNG") or getattr(im,"n_frames",1)!=1:
                raise Refusal("REPORT_FORMAT_UNSUPPORTED")
            if im.width*im.height>MAX_PIXELS:
                raise Refusal("REPORT_IMAGE_LIMIT")
            return ImageOps.exif_transpose(im).convert("RGB")


def mixed_words(original,digital,models):
    """Mask selectable words on the upright raster, then recognize the remaining visible material once."""
    from PIL import ImageDraw
    image=original.copy()
    width,height=image.size
    paint=ImageDraw.Draw(image)
    for word in digital:
        left,top,right,bottom=word.box
        paint.rectangle((math.floor(left*width)-1,math.floor(top*height)-1,
                         math.ceil(right*width)+1,math.ceil(bottom*height)+1),fill="white")
    return [*digital,*ocr_words(image,models,unmasked=original)]


def record_progress(stage, page, total):
    # Only counters and the current phase cross this private worker boundary.
    if os.environ.get("PTDS_REPORT_PROGRESS") == "1":
        path = Path("progress.tmp")
        path.write_text(f"{stage} {page} {total}", encoding="ascii")
        os.replace(path, "progress")


def examine(data,models,preview):
    import pypdfium2 as pdfium
    media=media_type(data)
    try:
        doc=pdfium.PdfDocument(data) if media=="application/pdf" else None
    except pdfium.PdfiumError as e:
        from pypdfium2.raw import FPDF_ERR_PASSWORD
        raise Refusal("REPORT_ENCRYPTED" if e.err_code==FPDF_ERR_PASSWORD else "REPORT_UNREADABLE") from e
    try:
        count=len(doc) if doc is not None else 1
        if not 1<=count<=MAX_PAGES or preview is not None and not 1<=preview<=count:
            raise Refusal("REPORT_PAGE_LIMIT")
        out={"format":"PTDS-REPORT/1","sha256":hashlib.sha256(data).hexdigest(),"media":media,"pages":[],"rows":[]}
        last_header=None
        block_count=0
        for number in ([preview] if preview is not None else range(1,count+1)):
            record_progress("PAGE", number, count)
            page=doc[number-1] if doc is not None else None
            try:
                image=None
                if page:
                    w,h=page.get_size()
                    if preview:
                        image=render_page(page,1600)
                    else:
                        import pypdfium2.raw as pdfraw
                        words=pdf_words(page)
                        if words and any(True for _ in page.get_objects(filter=[pdfraw.FPDF_PAGEOBJ_IMAGE])):
                            image=render_page(page,2300)
                            words=mixed_words(image,words,models)
                        elif not words:
                            image=render_page(page,2300)
                            words=ocr_words(image,models)
                else:
                    image=photo(data,media,models)
                    w,h=image.size
                    if preview is None:
                        words=ocr_words(image,models)
                if preview:
                    image.thumbnail((1600,1600))
                    buf=io.BytesIO()
                    image.save(buf,format="JPEG",quality=78)
                    return buf.getvalue()
                if len(words)>MAX_BLOCKS:
                    raise Refusal("REPORT_TEXT_LIMIT")
                reread = None
                if image is not None and MODEL is not None:
                    def reread(suspect, ordered, row, panel_end):
                        return read_scan_cells(image, suspect, ordered, row, panel_end)
                fields,last_header=parse_page(words,number,last_header,reread)
                if image is None:
                    image=render_page(page,1300)
                fields["notes"].extend(locate_ink(image,fields["blocks"],number))
                out["rows"].extend(fields.pop("rows"))
                block_count+=len(fields["blocks"])
                if block_count>MAX_BLOCKS or len(out["rows"])>MAX_ROWS:
                    raise Refusal("REPORT_TEXT_LIMIT")
                out["pages"].append({"number":str(number),"width":format(w,".2f"),"height":format(h,".2f"),**fields})
            finally:
                if page:
                    page.close()
        record_progress("ORGANIZING", count, count)
        if not any(p["blocks"] for p in out["pages"]):
            raise Refusal("REPORT_NO_TEXT")
        return (json.dumps(out,ensure_ascii=False,separators=(",",":"))+"\n").encode()
    finally:
        if doc is not None:
            doc.close()


def main():
    import contextlib
    # Some native OCR dependencies write progress messages directly to fd 1; stdout is the private reply channel.
    reply=os.dup(1)
    os.dup2(2,1)
    try:
        if len(sys.argv) not in (2,3):
            raise Refusal("REPORT_INPUT_INVALID")
        raw=sys.stdin.buffer.read(MAX_BYTES+1)
        if not 0<len(raw)<=MAX_BYTES:
            raise Refusal("REPORT_FILE_LIMIT")
        with contextlib.redirect_stdout(sys.stderr):
            result=examine(raw,Path(sys.argv[1]),int(sys.argv[2]) if len(sys.argv)==3 else None)
        with os.fdopen(reply,"wb") as sink:
            sink.write(result)
    except Exception as err:
        code=str(err) if isinstance(err,Refusal) else "REPORT_UNREADABLE"
        os.write(reply, json.dumps({"error":code}).encode())
        os.close(reply)
        sys.exit(2)


if __name__=="__main__":
    main()
