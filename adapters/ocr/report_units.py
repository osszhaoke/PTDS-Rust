"""Read raised decimal exponents from the positioned unit on the paper with the bundled OCR recogniser."""
import re

SCALED_UNIT = re.compile(r"^([×xX*]\s*10)([^/／]{0,8})(\s*[/／].+)$")
RAISED = str.maketrans("0123456789+-","⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻")


def read_unit(word, image, recognise):
    match=SCALED_UNIT.fullmatch(word.text.strip())
    if not match:
        return word
    import cv2
    import numpy as np
    from PIL import Image
    from dataclasses import replace
    width,height=image.size
    left,top,right,bottom=word.box
    pad=max(2,round((bottom-top)*height*.25))
    rect=(max(0,int(left*width)-pad),max(0,int(top*height)-pad),
          min(width,round(right*width)+pad),min(height,round(bottom*height)+pad))
    cell=image.crop(rect).convert("L")
    if min(cell.size)<6 or max(cell.size)>3000:
        return replace(word,score=min(word.score,.70))
    _,mask=cv2.threshold(np.asarray(cell),0,255,cv2.THRESH_BINARY_INV+cv2.THRESH_OTSU)
    _,_,stats,_=cv2.connectedComponentsWithStats(mask)
    glyphs=sorted((tuple(map(int,g[:4])) for g in stats[1:] if g[4]>=3),key=lambda g:g[0])
    uncertain=replace(word,score=min(word.score,.70))
    if len(glyphs)<5:
        return uncertain
    # For the printed prefix x10 the raised glyphs follow the baseline zero.
    _,zero_top,_,zero_height=glyphs[2]
    if zero_height<6:
        return uncertain
    raised=[]
    for x,y,w,h in glyphs[3:]:
        if y+h > zero_top+zero_height*.78 or y > zero_top+zero_height*.45:
            break
        raised.append((x,y,w,h))
    if not raised:
        return word if len(glyphs)==5 and not match[2] else uncertain
    if len(raised)>3 or 3+len(raised)>=len(glyphs):
        return uncertain
    # The following slash is baseline height. Detached ink or a clipped cell remains for review.
    if glyphs[3+len(raised)][3]<zero_height*.72:
        return uncertain
    digits=[]
    scores=[]
    for x,y,w,h in raised:
        # Isolate the component rather than allowing the neighbouring slash to enter the crop.
        box=Image.new("L",(w+4,h+4),255)
        box.paste(cell.crop((x,y,x+w,y+h)),(2,2))
        variants=[]
        for size in (32,48):
            resized=box.resize((max(1,round(size*box.width/box.height)),size),Image.Resampling.LANCZOS)
            variants.append(np.asarray(resized.convert("RGB")))
        result=[(r["rec_text"].strip(),float(r["rec_score"])) for r in recognise(variants)]
        if len(result)!=2 or result[0][0]!=result[1][0] or not re.fullmatch(r"[0-9+-]",result[0][0]):
            return uncertain
        if min(score for _,score in result)<.93:
            return uncertain
        digits.append(result[0][0])
        scores.extend(score for _,score in result)
    exponent="".join(digits)
    if not re.fullmatch(r"[+-]?\d{1,3}",exponent):
        return uncertain
    return replace(word,text=match[1]+exponent.translate(RAISED)+match[3],score=min(word.score,*scores))

