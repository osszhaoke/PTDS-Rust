import {t} from './catalog_common.js';

export function readinessMessage(brand:string,code:string) {
  if(code==='WHOOP_APP_NOT_CONFIGURED'||code==='WHOOP_SUPPLEMENT_REQUIRED')
    return t('此版本缺少已验证的 WHOOP 应用配置。已有保存仍可查看。','This version has no verified WHOOP application settings. Existing saves remain available.');
  if(['WHOOP_SUPPLEMENT_EXPIRED','RUNTIME_ACCESS_DISABLED','DEVICE_CAPABILITY_EXPIRED'].includes(code))
    return t(brand+' 读取许可已过期。已有保存仍可查看。',brand+' read access has expired. Existing saves remain available.');
  if(code==='WHOOP_SUPPLEMENT_BINDING'||code==='DEVICE_CAPABILITY_BINDING')
    return t('设置与当前节点或空间不匹配。请返回自己已连接的空间。','These settings belong to another node or space. Open your own connected space.');
  if(code.startsWith('WHOOP_SUPPLEMENT_'))
    return t('WHOOP 配置未通过签名或格式校验。此版本无法用这份配置连接。','WHOOP settings failed signature or format verification. This version cannot use them.');
  if(brand==='Garmin')return t('此 Garmin 接入方式尚未配置。个人 API 可按账号服务区检查个人密钥。','This Garmin connection is unconfigured. For the personal API, check the personal key and account region.');
  if(brand==='Soma Loop')return t('连接腕带需要支持 Soma Loop 的 iPhone 配对和本机传输。','Pair the band on a supported iPhone with local delivery enabled.');
  return t(brand+' 在当前空间尚未就绪。已有保存仍可查看。',brand+' is unavailable in this space. Existing saves remain available.');
}
