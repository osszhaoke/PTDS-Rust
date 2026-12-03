// swift-tools-version: 6.0
import PackageDescription
let package = Package(name:"PTDSSyntheticReview", platforms:[.macOS(.v13)], products:[.executable(name:"PTDSSyntheticReview",targets:["PTDSSyntheticReview"])], targets:[.executableTarget(name:"PTDSSyntheticReview",path:".",sources:["Shared/ReviewModel.swift","Shared/OCRTransport.swift","Mac/ReviewWindow.swift","Mac/main.swift"])], swiftLanguageModes:[.v5])
