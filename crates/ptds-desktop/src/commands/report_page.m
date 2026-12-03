// Rasterize a selected original page in memory. No file or URL is opened by this port.
#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <ImageIO/ImageIO.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <math.h>

static const size_t edge = 1600;

static CGImageRef pdfImage(NSData *data, unsigned page) {
    CGDataProviderRef provider = CGDataProviderCreateWithCFData((__bridge CFDataRef)data);
    if (!provider) return NULL;
    CGPDFDocumentRef pdf = CGPDFDocumentCreateWithProvider(provider);
    CGDataProviderRelease(provider);
    if (!pdf) return NULL;
    CGImageRef result = NULL;
    size_t count = CGPDFDocumentGetNumberOfPages(pdf);
    CGPDFPageRef selected = page > 0 && page <= count && count <= 32 ? CGPDFDocumentGetPage(pdf,page) : NULL;
    if (selected && CGPDFDocumentIsUnlocked(pdf)) {
        CGRect box = CGRectIntersection(CGPDFPageGetBoxRect(selected,kCGPDFMediaBox),CGPDFPageGetBoxRect(selected,kCGPDFCropBox));
        CGFloat width = box.size.width, height = box.size.height;
        if (abs(CGPDFPageGetRotationAngle(selected)) % 180 == 90) { CGFloat tmp=width; width=height; height=tmp; }
        if (width > 0 && height > 0 && isfinite(width+height)) {
            CGFloat scale = MIN(3.0,edge/MAX(width,height));
            size_t w = MAX(1,lround(width*scale)), h = MAX(1,lround(height*scale));
            CGColorSpaceRef colors = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
            CGContextRef ctx = CGBitmapContextCreate(NULL,w,h,8,0,colors,kCGImageAlphaNoneSkipLast);
            CGColorSpaceRelease(colors);
            if (ctx) {
                CGRect target = CGRectMake(0,0,w,h);
                CGContextSetRGBFillColor(ctx,1,1,1,1); CGContextFillRect(ctx,target);
                // Expand the page coordinate system to the raster. The PDF drawing
                // transform handles the crop origin and rotation in page units.
                CGContextScaleCTM(ctx,(CGFloat)w/width,(CGFloat)h/height);
                CGRect paper=CGRectMake(0,0,width,height);
                CGContextConcatCTM(ctx,CGPDFPageGetDrawingTransform(selected,kCGPDFCropBox,paper,0,true));
                CGContextDrawPDFPage(ctx,selected);
                result=CGBitmapContextCreateImage(ctx); CGContextRelease(ctx);
            }
        }
    }
    CGPDFDocumentRelease(pdf);
    return result;
}

static CGImageRef photoImage(NSData *data, unsigned page) {
    if (page != 1) return NULL;
    CGImageSourceRef source=CGImageSourceCreateWithData((__bridge CFDataRef)data,NULL);
    if (!source) return NULL;
    size_t count=CGImageSourceGetCount(source);
    CFStringRef type=CGImageSourceGetType(source);
    bool heic=type && (CFEqual(type,(__bridge CFStringRef)UTTypeHEIC.identifier) ||
                  CFEqual(type,(__bridge CFStringRef)UTTypeHEIF.identifier));
    size_t index=heic ? CGImageSourceGetPrimaryImageIndex(source) : 0;
    if (index>=count || (!heic && count!=1)) {
        CFRelease(source);
        return NULL;
    }
    NSDictionary *props=CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(source,index,NULL));
    double width=[props[(__bridge NSString*)kCGImagePropertyPixelWidth] doubleValue];
    double height=[props[(__bridge NSString*)kCGImagePropertyPixelHeight] doubleValue];
    NSDictionary *options=@{(__bridge NSString*)kCGImageSourceCreateThumbnailFromImageAlways:@YES,
        (__bridge NSString*)kCGImageSourceCreateThumbnailWithTransform:@YES,
        (__bridge NSString*)kCGImageSourceThumbnailMaxPixelSize:@(edge)};
    CGImageRef image=NULL;
    if (width>0 && height>0 && width*height<=48000000)
        image=CGImageSourceCreateThumbnailAtIndex(source,index,(__bridge CFDictionaryRef)options);
    CFRelease(source);
    return image;
}

size_t ptds_report_page(const unsigned char *bytes, size_t count, unsigned page,
                        unsigned char *target, size_t capacity) {
    @autoreleasepool {
        if (!bytes || !count || count>10*1024*1024 || !target) return 0;
        NSData *data=[NSData dataWithBytesNoCopy:(void*)bytes length:count freeWhenDone:NO];
        CGImageRef image=count>=5 && !memcmp(bytes,"%PDF-",5) ? pdfImage(data,page) : photoImage(data,page);
        if (!image) return 0;
        NSMutableData *output=[NSMutableData data];
        CGImageDestinationRef dest=CGImageDestinationCreateWithData((__bridge CFMutableDataRef)output,(__bridge CFStringRef)UTTypeJPEG.identifier,1,NULL);
        bool ok=false;
        if (dest) {
            NSDictionary *options=@{(__bridge NSString*)kCGImageDestinationLossyCompressionQuality:@0.78};
            CGImageDestinationAddImage(dest,image,(__bridge CFDictionaryRef)options);
            ok=CGImageDestinationFinalize(dest);
            CFRelease(dest);
        }
        CGImageRelease(image);
        if (!ok || !output.length || output.length>capacity) return 0;
        memcpy(target,output.bytes,output.length);
        return output.length;
    }
}

