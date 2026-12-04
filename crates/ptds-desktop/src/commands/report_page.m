// Rasterize a selected original page in memory. No file or URL is opened by this port.
#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <ImageIO/ImageIO.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <math.h>
#import <Vision/Vision.h>
#import <dispatch/dispatch.h>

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



// The caller supplies bytes selected for this preview. No path or Store handle crosses this interface.
int ptds_preview_pdf_pages(const unsigned char *bytes, size_t count) {
    @autoreleasepool {
        if (!bytes || count<5 || count>10*1024*1024 || memcmp(bytes,"%PDF-",5)) return 0;
        CGDataProviderRef provider=CGDataProviderCreateWithData(NULL,bytes,count,NULL);
        if (!provider) return 0;
        CGPDFDocumentRef pdf=CGPDFDocumentCreateWithProvider(provider);
        CGDataProviderRelease(provider);
        if (!pdf) return 0;
        size_t pages=CGPDFDocumentGetNumberOfPages(pdf);
        int result=!CGPDFDocumentIsUnlocked(pdf) ? -1 : pages>32 ? -2 : (int)pages;
        CGPDFDocumentRelease(pdf);
        return result;
    }
}

NSInteger ptds_vision_lines(const unsigned char *pixels, size_t width, size_t height,
                            unsigned char *output, size_t capacity,
                            bool (*stopped)(const void *), const void *context) {
    @autoreleasepool {
        if (!pixels || !output || !stopped || !width || !height || width>2048 || height>2048) return -1;
        CGColorSpaceRef gray=CGColorSpaceCreateDeviceGray();
        CGDataProviderRef provider=CGDataProviderCreateWithData(NULL,pixels,width*height,NULL);
        CGImageRef image=(gray && provider) ? CGImageCreate(width,height,8,8,width,gray,kCGImageAlphaNone,
            provider,NULL,false,kCGRenderingIntentDefault) : NULL;
        if (provider) CGDataProviderRelease(provider);
        if (gray) CGColorSpaceRelease(gray);
        if (!image) return -1;

        VNRecognizeTextRequest *request=[[VNRecognizeTextRequest alloc] init];
        request.recognitionLevel=VNRequestTextRecognitionLevelAccurate;
        request.usesLanguageCorrection=NO;
        NSArray<NSString *> *supported=[VNRecognizeTextRequest supportedRecognitionLanguagesForTextRecognitionLevel:
            request.recognitionLevel revision:request.revision error:NULL];
        NSMutableArray<NSString *> *languages=[NSMutableArray array];
        for (NSString *language in @[@"en-US", @"zh-Hans", @"zh-Hant"]) {
            if ([supported containsObject:language]) [languages addObject:language];
        }
        if (languages.count) request.recognitionLanguages=languages;
        VNImageRequestHandler *handler=[[VNImageRequestHandler alloc] initWithCGImage:image options:@{}];
        CGImageRelease(image);

        dispatch_queue_t queue=dispatch_queue_create("org.ptds.ocr.cancel",DISPATCH_QUEUE_SERIAL);
        dispatch_source_t timer=dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER,0,0,queue);
        dispatch_source_set_timer(timer,dispatch_time(DISPATCH_TIME_NOW,100*NSEC_PER_MSEC),
                                  100*NSEC_PER_MSEC,20*NSEC_PER_MSEC);
        dispatch_source_set_event_handler(timer,^{ if (stopped(context)) [request cancel]; });
        dispatch_semaphore_t stoppedTimer=dispatch_semaphore_create(0);
        dispatch_source_set_cancel_handler(timer,^{ dispatch_semaphore_signal(stoppedTimer); });
        dispatch_resume(timer);
        NSError *error=nil;
        BOOL ok=[handler performRequests:@[request] error:&error];
        dispatch_source_cancel(timer);
        dispatch_semaphore_wait(stoppedTimer,DISPATCH_TIME_FOREVER);
        if (!ok || error || stopped(context)) return -1;

        NSMutableArray *lines=[NSMutableArray array];
        for (VNRecognizedTextObservation *observation in request.results) {
            NSString *text=[observation topCandidates:1].firstObject.string;
            if (!text.length) continue;
            text=[[text componentsSeparatedByCharactersInSet:NSCharacterSet.controlCharacterSet] componentsJoinedByString:@" "];
            if (lines.count>=512 || [text lengthOfBytesUsingEncoding:NSUTF8StringEncoding]>4096) return -2;
            CGRect b=observation.boundingBox;
            if (CGRectIsEmpty(b) || !isfinite(b.origin.x+b.origin.y+b.size.width+b.size.height)) continue;
            int x1=(int)floor(10000*fmax(0,fmin(1,CGRectGetMinX(b))));
            int y1=(int)floor(10000*fmax(0,fmin(1,1-CGRectGetMaxY(b))));
            int x2=(int)ceil(10000*fmax(0,fmin(1,CGRectGetMaxX(b))));
            int y2=(int)ceil(10000*fmax(0,fmin(1,1-CGRectGetMinY(b))));
            if (x1<x2 && y1<y2) [lines addObject:@{@"text":text,@"bounds":@[@(x1),@(y1),@(x2),@(y2)]}];
        }
        NSData *json=[NSJSONSerialization dataWithJSONObject:lines options:0 error:&error];
        if (!json || error) return -1;
        if (json.length>capacity) return -2;
        memcpy(output,json.bytes,json.length);
        return (NSInteger)json.length;
    }
}
