"""Find a local overexposure edge that can interrupt a printed character on the upright paper."""
import numpy as np


class ExposureMap:
    def __init__(self, image):
        luminance = image.convert("L")
        luminance.thumbnail((1800, 1800))
        self.pixels = np.asarray(luminance)
        self.height, self.width = self.pixels.shape

    def can_hide_ink(self, box):
        left, top, right, bottom = (
            round(v*size) for v, size in zip(box, (self.width, self.height, self.width, self.height))
        )
        height = bottom-top
        if height < 4 or right <= left:
            return False
        x0, y0 = max(0, left-2*height), max(0, top-2*height)
        area = self.pixels[y0:bottom+2*height, x0:right+2*height]
        if not area.size:
            return False
        # Uniformly white paper alone is not evidence that any character is hidden.
        paper = float(np.median(area))
        threshold = max(235, paper+24)
        if threshold > 254 or area.max() < threshold:
            return False
        l, r = left-x0, right-x0
        t, b = top-y0, bottom-y0
        return (self._crosses_text(area, t, b, l, r, height, paper, threshold)
                or self._crosses_text(area.T, l, r, t, b, height, paper, threshold))

    @staticmethod
    def _crosses_text(area, top, bottom, left, right, height, paper, threshold):
        margin = max(1, (bottom-top)//5)
        band = area[top+margin:max(top+margin+1, bottom-margin)]
        if not band.size:
            return False
        bright = (band >= threshold).mean(axis=0) >= .7
        edges = np.diff(np.r_[False, bright, False].astype(np.int8))
        for start, end in zip(np.flatnonzero(edges == 1), np.flatnonzero(edges == -1)):
            if end-start < max(3,height*.38):
                continue
            # Require a bright plateau with a hard edge immediately beside remaining ink.
            for edge, a, b in ((start,start-height//2,start), (end,end,end+height//2)):
                if left-height*.3 <= edge <= right+height*.3:
                    near = band[:,max(0,a):min(band.shape[1],b)]
                    if np.count_nonzero(near < paper-28) >= max(3,height//4):
                        return True
        return False
