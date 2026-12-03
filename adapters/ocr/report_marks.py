"""Locate visible marks on the upright source image. A location identifies ink, never a signer."""
import re

STAMP_LABEL = re.compile(r"^(?:印章|盖章|公章|盖印|seal\b|stamp\b)",re.I)
SIGN_LABEL = re.compile(r"^(?:签字|签名|签发人|签章|signature\b|signed by\b)",re.I)


def label_kind(text):
    if SIGN_LABEL.match(text):
        return "SIGNATURE"
    if STAMP_LABEL.match(text):
        return "STAMP"
    return None


def locate_ink(image, blocks, number):
    """Find enclosed coloured marks by outline geometry. Retain the source text and whole mark extent."""
    import cv2
    import numpy as np
    small=image.convert("RGB")
    small.thumbnail((1300,1300))
    rgb=np.asarray(small,dtype=np.int16)
    h,w=rgb.shape[:2]
    red,green,blue=rgb[:,:,0],rgb[:,:,1],rgb[:,:,2]
    colored=((red-green>45)&(red-blue>38))|((blue-red>40)&(blue-green>27))
    mask=np.uint8(colored)*255
    radius=max(1,round(min(h,w)/650))
    kernel=cv2.getStructuringElement(cv2.MORPH_ELLIPSE,(radius*2+1,radius*2+1))
    mask=cv2.morphologyEx(mask,cv2.MORPH_CLOSE,kernel)
    contours,hierarchy=cv2.findContours(mask,cv2.RETR_CCOMP,cv2.CHAIN_APPROX_SIMPLE)
    if hierarchy is None:
        return []
    marks=[]
    for i,contour in enumerate(contours):
        child=int(hierarchy[0,i,2])
        if hierarchy[0,i,3]>=0 or child<0:
            continue
        x,y,cw,ch=cv2.boundingRect(contour)
        if not (.025*w<=cw<=.56*w and .011*h<=ch<=.30*h and .4<=cw/ch<=6.5):
            continue
        outer=cv2.contourArea(contour)
        if outer < .48*cw*ch:
            continue
        largest_hole=0.
        while child>=0:
            largest_hole=max(largest_hole,cv2.contourArea(contours[child]))
            child=int(hierarchy[0,child,0])
        if largest_hole<.2*outer:
            continue
        box=[round(10000*v/d) for v,d in ((x,w),(y,h),(x+cw,w),(y+ch,h))]
        words=[]
        for block in blocks:
            left,top,right,bottom=map(int,block["box"])
            if box[0] <= (left+right)/2 <= box[2] and box[1] <= (top+bottom)/2 <= box[3]:
                words.append(block["text"])
        marks.append({"kind":"INK_MARK","text":" ".join(words)[:4096],"box":list(map(str,box)),"page":str(number)})
    return sorted(marks,key=lambda item:tuple(map(int,(item["box"][1],item["box"][0]))))[:32]

