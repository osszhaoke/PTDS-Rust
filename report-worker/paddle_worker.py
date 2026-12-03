"""Paddle B0 candidate worker. Shared transport/segmentation does not run baseline engine."""
import pathlib,sys
sys.path.insert(0,str(pathlib.Path(__file__).resolve().parent))

def initialize(config, *, recognition_batch_size=6):
    from paddleocr import PaddleOCR
    return PaddleOCR(text_detection_model_name='PP-OCRv6_small_det',text_detection_model_dir=config['det'],text_recognition_model_name='PP-OCRv6_small_rec',text_recognition_model_dir=config['rec'],use_doc_orientation_classify=False,use_doc_unwarping=False,use_textline_orientation=False,device='cpu',text_recognition_batch_size=recognition_batch_size,cpu_threads=1,enable_mkldnn=False,text_rec_score_thresh=0.0)

def predict(image,model):
    import numpy as np
    result=model.predict(np.asarray(image)[:,:,::-1])[0]
    texts=list(result['rec_texts']);scores=[float(x) for x in result['rec_scores']]
    def values(x):
        if hasattr(x,'tolist'):x=x.tolist()
        return [values(v) for v in x] if isinstance(x,(list,tuple)) else str(x)
    return {'text':' '.join(texts),'confidence':None if not scores else str(min(scores)),'word_count':str(len(texts)),'raw':{'format':'PADDLE_OCR_RESULT_SUBSET','rec_texts':texts,'rec_scores':[str(x) for x in scores],'rec_polys':[values(x) for x in result['rec_polys']],'dt_polys':[values(x) for x in result['dt_polys']]}}

if __name__=='__main__':
    from tesseract_worker import serve
    serve('PADDLEOCR',initialize,predict)
