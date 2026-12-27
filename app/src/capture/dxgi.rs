use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication,
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
};

pub struct DxgiCapture {
    _device: ID3D11Device, // COM lifetime anchor
    ctx: ID3D11DeviceContext,
    dupl: IDXGIOutputDuplication,
    staging: ID3D11Texture2D,
    width: u32,
    height: u32,
    /// staging 已存有一張完整畫面；畫面沒變時可直接沿用。
    has_frame: std::cell::Cell<bool>,
}

/// 持有一張 DXGI 畫面，讀取完成或提早失敗時都會釋放。
pub struct DxgiFrame<'a> {
    capture: &'a DxgiCapture,
    /// false：畫面自上次擷取後沒有變化，沿用 staging，不需釋放 DXGI 畫面。
    held: bool,
}

impl DxgiFrame<'_> {
    /// 借出這張畫面的 BGRA 像素與每列位元組數（可能含列尾補白）；結束後釋放畫面。
    pub fn with_pixels<T>(
        self,
        read: impl FnOnce(&[u8], usize) -> Result<T, String>,
    ) -> Result<T, String> {
        self.capture.with_mapped_staging(read)
    }
}

impl Drop for DxgiFrame<'_> {
    fn drop(&mut self) {
        if self.held {
            unsafe { self.capture.dupl.ReleaseFrame() }.ok();
        }
    }
}

impl DxgiCapture {
    pub fn new() -> Result<Self, String> {
        let factory: IDXGIFactory1 =
            unsafe { CreateDXGIFactory1() }.map_err(|e| format!("CreateDXGIFactory1: {e}"))?;

        let adapter =
            unsafe { factory.EnumAdapters1(0) }.map_err(|e| format!("EnumAdapters1: {e}"))?;

        let mut device = None;
        unsafe {
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
        }
        .map_err(|e| format!("D3D11CreateDevice: {e}"))?;
        let device = device.ok_or("D3D11 device missing")?;

        let output = unsafe { adapter.EnumOutputs(0) }.map_err(|e| format!("EnumOutputs: {e}"))?;
        let output1: IDXGIOutput1 = output.cast().map_err(|e| format!("cast Output1: {e}"))?;

        let dupl = unsafe { output1.DuplicateOutput(&device) }
            .map_err(|e| format!("DuplicateOutput: {e}"))?;

        let dupl_desc = unsafe { dupl.GetDesc() };
        let width = dupl_desc.ModeDesc.Width;
        let height = dupl_desc.ModeDesc.Height;

        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: Default::default(),
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: Default::default(),
        };

        let mut staging = None;
        unsafe { device.CreateTexture2D(&staging_desc, None, Some(&mut staging)) }
            .map_err(|e| format!("CreateTexture2D: {e}"))?;
        let staging = staging.ok_or("D3D11 staging texture missing")?;

        let ctx =
            unsafe { device.GetImmediateContext() }.map_err(|e| format!("GetContext: {e}"))?;

        log::info!("DXGI capture initialized: {}x{}", width, height,);

        Ok(Self {
            _device: device,
            ctx,
            dupl,
            staging,
            width,
            height,
            has_frame: std::cell::Cell::new(false),
        })
    }

    /// 取得畫面，尚無任何畫面時最多等 1 秒；供背景準備使用。
    pub fn acquire_frame(&self) -> Result<DxgiFrame<'_>, String> {
        self.acquire_within(std::time::Duration::from_millis(1000))
    }

    /// 按下快捷鍵時使用：尚無任何畫面時也只等一個畫面更新週期。
    pub fn acquire_ready_frame(&self) -> Result<DxgiFrame<'_>, String> {
        self.acquire_within(std::time::Duration::from_millis(16))
    }

    /// 取得畫面並排入 GPU 複製；回傳值負責釋放 DXGI 畫面。
    fn acquire_within(&self, first_wait: std::time::Duration) -> Result<DxgiFrame<'_>, String> {
        // DXGI 只在畫面有變化時才交出新畫面；畫面靜止時原本會卡滿 1 秒再重建。
        // 已有上一張畫面時只等一個畫面更新週期，逾時代表畫面沒變，直接沿用 staging。
        let deadline = std::time::Instant::now() + first_wait;
        loop {
            let has_frame = self.has_frame.get();
            let timeout = if has_frame {
                16
            } else {
                deadline
                    .saturating_duration_since(std::time::Instant::now())
                    .as_millis()
                    .max(1) as u32
            };
            let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource = None;
            let acquired = unsafe {
                self.dupl
                    .AcquireNextFrame(timeout, &mut frame_info, &mut resource)
            };
            if let Err(e) = acquired {
                if has_frame && e.code() == DXGI_ERROR_WAIT_TIMEOUT {
                    return Ok(DxgiFrame {
                        capture: self,
                        held: false,
                    });
                }
                return Err(format!("AcquireNextFrame: {e}"));
            }

            let frame = DxgiFrame {
                capture: self,
                held: true,
            };
            // LastPresentTime 為 0 代表只有滑鼠游標更新、桌面影像沒有更新。
            // 剛建立的 duplication 第一張常是這種畫面，其材質是全黑的，不能當截圖。
            if frame_info.LastPresentTime == 0 {
                if has_frame {
                    return Ok(frame); // staging 仍是上一張完整畫面
                }
                drop(frame);
                if std::time::Instant::now() >= deadline {
                    return Err("DXGI 逾時仍未取得桌面畫面".into());
                }
                continue;
            }

            let resource = resource.ok_or("DXGI 沒有回傳畫面資源")?;
            let tex: ID3D11Texture2D = resource.cast().map_err(|e| format!("cast tex: {e}"))?;
            unsafe {
                self.ctx.CopyResource(&self.staging, &tex);
                // 立刻送出複製指令：顯示卡回傳像素的同時，主程式可先建立視窗與緩衝區。
                self.ctx.Flush();
            }
            self.has_frame.set(true);
            return Ok(frame);
        }
    }

    pub fn screen_size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// 在同一個作用域內存取映射像素，包含錯誤回傳都會解除映射。
    fn with_mapped_staging<T>(
        &self,
        read: impl FnOnce(&[u8], usize) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.ctx
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        }
        .map_err(|error| format!("Map: {error}"))?;
        struct Mapping<'a>(&'a DxgiCapture);
        impl Drop for Mapping<'_> {
            fn drop(&mut self) {
                unsafe { self.0.ctx.Unmap(&self.0.staging, 0) }
            }
        }
        let _mapping = Mapping(self);
        let stride = mapped.RowPitch as usize;
        let len = stride
            .checked_mul(self.height as usize)
            .filter(|&n| n <= isize::MAX as usize)
            .ok_or("DXGI 畫面過大")?;
        if mapped.pData.is_null() || stride < self.width as usize * 4 || len == 0 {
            return Err("DXGI 回傳無效的畫面緩衝區".into());
        }
        // Map succeeded and the guard keeps this staging texture mapped for the callback.
        let pixels = unsafe { std::slice::from_raw_parts(mapped.pData.cast(), len) };
        read(pixels, stride)
    }

    /// 只配置選區大小的 RGBA 圖片，直接跳過每列末端的 GPU padding。
    pub fn read_region(&self, x: u32, y: u32, w: u32, h: u32) -> Result<image::RgbaImage, String> {
        self.with_mapped_staging(|pixels, stride| {
            super::crop_bgra_to_rgba(pixels, self.width, stride, x, y, w, h)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::DxgiCapture;

    include!("../../tests/3_tests/capture.dxgi.tests.rs");
}
