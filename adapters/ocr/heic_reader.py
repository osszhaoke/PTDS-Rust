"""Decode the primary still image with bundled libheif and its HEVC decoder. Container rotations apply once."""
import ctypes as c
from pathlib import Path
from PIL import Image

class Result(c.Structure):
    _fields_=[("code",c.c_int),("subcode",c.c_int),("message",c.c_char_p)]

def primary_rgb(data,runtime,max_pixels):
    lib=c.CDLL(str(Path(runtime)/"lib/heif/libheif.1.dylib"))
    ptr=c.c_void_p
    def bind(name,returns,*args):
        fn=getattr(lib,name);fn.restype=returns;fn.argtypes=list(args);return fn
    alloc=bind("heif_context_alloc",ptr)
    free=bind("heif_context_free",None,ptr)
    load=bind("heif_context_read_from_memory_without_copy",Result,ptr,ptr,c.c_size_t,ptr)
    primary=bind("heif_context_get_primary_image_handle",Result,ptr,c.POINTER(ptr))
    release_handle=bind("heif_image_handle_release",None,ptr)
    width=bind("heif_image_handle_get_width",c.c_int,ptr);height=bind("heif_image_handle_get_height",c.c_int,ptr)
    decode=bind("heif_decode_image",Result,ptr,c.POINTER(ptr),c.c_int,c.c_int,ptr)
    release_image=bind("heif_image_release",None,ptr)
    plane=bind("heif_image_get_plane_readonly",ptr,ptr,c.c_int,c.POINTER(c.c_int))
    image_w=bind("heif_image_get_width",c.c_int,ptr,c.c_int);image_h=bind("heif_image_get_height",c.c_int,ptr,c.c_int)
    def check(status):
        if status.code:raise ValueError("HEIC_DECODE_FAILED")
    def dims(w,h):
        if w<=0 or h<=0 or w*h>max_pixels:raise ValueError("REPORT_IMAGE_LIMIT")
    context=alloc()
    if not context:raise ValueError("HEIC_DECODE_FAILED")
    handle=ptr();image=ptr()
    try:
        # The original byte buffer remains alive until the context is disposed.
        check(load(context,c.cast(c.c_char_p(data),ptr),len(data),None))
        check(primary(context,c.byref(handle)));dims(width(handle),height(handle))
        # libheif public enums: RGB = 1, interleaved RGB = 10, interleaved channel = 10.
        check(decode(handle,c.byref(image),1,10,None))
        w,h=image_w(image,10),image_h(image,10);dims(w,h)
        stride=c.c_int();base=plane(image,10,c.byref(stride))
        if not base or not w*3<=stride.value<=w*3+4096:raise ValueError("HEIC_INVALID_STRIDE")
        return Image.frombytes("RGB",(w,h),c.string_at(base,stride.value*h),"raw","RGB",stride.value)
    finally:
        if image:release_image(image)
        if handle:release_handle(handle)
        free(context)

